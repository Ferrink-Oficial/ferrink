import sys
from pathlib import Path
from types import ModuleType, SimpleNamespace
import unittest
from unittest.mock import patch

from bench.engines import renderer


class Page:
    def __init__(self, browser):
        self.browser = browser
        self.events = {}
        self.error = None
        self.calls = 0
        self.closed = False

    def on(self, event, callback):
        self.events[event] = callback

    def emulate_media(self, **kwargs):
        pass

    def goto(self, *args, **kwargs):
        self.calls += 1
        if self.error:
            raise self.error

    def wait_for_function(self, script, **kwargs):
        pass

    def pdf(self, **kwargs):
        return b"%PDF-1.7\n%%EOF\n"

    def is_closed(self):
        return self.closed


class Browser:
    def __init__(self):
        self.page = Page(self)
        self.connected = True
        self.events = {}
        self.close_count = 0

    def on(self, event, callback):
        self.events[event] = callback

    def new_context(self, **kwargs):
        self.context = SimpleNamespace(new_page=lambda: self.page, close=lambda: None)
        self.context.route = lambda pattern, callback: setattr(self.context, "handler", callback)
        self.context.route_web_socket = lambda pattern, callback: setattr(self.context, "socket_handler", callback)
        return self.context

    def is_connected(self):
        return self.connected

    def close(self):
        self.close_count += 1
        self.connected = False


class PlaywrightContext:
    def __init__(self):
        self.browsers = []
        self.chromium = SimpleNamespace(launch=self.launch)

    def launch(self, **kwargs):
        browser = Browser()
        self.browsers.append(browser)
        return browser

    def __enter__(self):
        return self

    def __exit__(self, *args):
        pass


class ChromiumRecoveryTests(unittest.TestCase):
    def setUp(self):
        self.playwright = PlaywrightContext()
        sync = ModuleType("playwright.sync_api")
        sync.sync_playwright = lambda: self.playwright
        self.modules = patch.dict(sys.modules, {"playwright": ModuleType("playwright"),
                                                "playwright.sync_api": sync})
        self.modules.start()
        self.addCleanup(self.modules.stop)
        self.path = Path("/tmp/fixture.html")

    def test_disconnect_fails_once_and_next_job_uses_new_browser(self):
        with renderer("chromium") as render:
            first = self.playwright.browsers[0]
            render(self.path, "first")
            render(self.path, "second")
            self.assertEqual(len(self.playwright.browsers), 1)
            failure = RuntimeError("browser disconnected")
            first.page.error = failure
            first.connected = False
            with self.assertRaises(RuntimeError) as caught:
                render(self.path, "failed")
            self.assertIs(caught.exception, failure)
            self.assertEqual(first.page.calls, 3)
            self.assertEqual(len(self.playwright.browsers), 1)
            self.assertEqual(render.restarts, 0)
            render(self.path, "next")
            self.assertEqual(render.restarts, 1)
            self.assertEqual(len(self.playwright.browsers), 2)
            self.assertEqual(self.playwright.browsers[1].page.calls, 1)
            self.assertEqual(first.close_count, 1)
        self.assertEqual(self.playwright.browsers[1].close_count, 1)

    def test_crash_event_recovers_but_ordinary_error_does_not_restart(self):
        with renderer("chromium") as render:
            first = self.playwright.browsers[0]
            first.page.error = RuntimeError("invalid document")
            with self.assertRaisesRegex(RuntimeError, "invalid document"):
                render(self.path, "bad")
            first.page.error = None
            render(self.path, "good")
            self.assertEqual(len(self.playwright.browsers), 1)
            first.page.events["crash"]()
            render(self.path, "after crash")
            self.assertEqual(len(self.playwright.browsers), 2)

    def test_http_route_blocks_other_origins(self):
        with renderer("chromium") as render:
            render(self.path, "document")
            context = self.playwright.browsers[0].context
            actions = []
            route = SimpleNamespace(request=SimpleNamespace(url="http://127.0.0.1/secret"),
                                    abort=lambda: actions.append("blocked"))
            context.handler(route)
            self.assertEqual(actions, ["blocked"])
            context.socket_handler(SimpleNamespace(close=lambda: actions.append("socket closed")))
            self.assertEqual(actions, ["blocked", "socket closed"])

    def test_timeout_is_reported_and_next_job_recovers(self):
        with renderer("chromium") as render:
            first = self.playwright.browsers[0]
            first.page.error = TimeoutError("navigation timed out")
            with self.assertRaisesRegex(TimeoutError, "timed out"):
                render(self.path, "slow")
            first.page.error = None
            render(self.path, "next")
            self.assertEqual(len(self.playwright.browsers), 1)

    def test_relaunch_failure_is_not_hidden_or_retried(self):
        with renderer("chromium") as render:
            first = self.playwright.browsers[0]
            render(self.path, "first")
            first.page.events["crash"]()
            with patch.object(self.playwright.chromium, "launch", side_effect=RuntimeError("launch failed")) as launch:
                with self.assertRaisesRegex(RuntimeError, "launch failed"):
                    render(self.path, "next")
                self.assertEqual(launch.call_count, 1)
                self.assertEqual(render.restarts, 1)


if __name__ == "__main__":
    unittest.main()
