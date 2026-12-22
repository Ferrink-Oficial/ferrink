//! Opt-in execution for trusted templates. Only text crosses the VM boundary.
use crate::diagnostics::{ErrorCode, PipelineStage, RenderError};
use crate::options::{CancelToken, RenderLimits};
use crate::parse::{DomNode, DomNodeKind, ParsedDom};
use rquickjs::{Context, Function, Object, Runtime};
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

fn error(code: ErrorCode, message: &str) -> RenderError {
    RenderError::new(code, PipelineStage::Parsing, message, vec![])
}

#[derive(Default)]
struct Template<'a> {
    scripts: Vec<String>,
    targets: Vec<(String, &'a mut Vec<DomNode>, usize, usize)>,
}

impl<'a> Template<'a> {
    fn collect(&mut self, node: &'a mut DomNode, depth: usize) -> Result<(), RenderError> {
        if let DomNodeKind::Element { tag, attrs } = &node.kind {
            // Foreign content keeps its original normalization/security checks.
            if matches!(tag.as_str(), "svg" | "math" | "template" | "noscript") {
                return Ok(());
            }
            if tag == "script" {
                if attrs.iter().any(|a| match a.name.as_str() {
                    "type" => !matches!(
                        a.value.trim().to_ascii_lowercase().as_str(),
                        "" | "text/javascript" | "application/javascript"
                    ),
                    "src" | "async" | "defer" | "nomodule" => true,
                    _ => false,
                }) {
                    return Err(error(
                        ErrorCode::UnsupportedFeature,
                        "Only synchronous inline classic scripts are supported",
                    ));
                }
                let mut script = String::new();
                for child in &node.children {
                    if let DomNodeKind::Text(t) = &child.kind {
                        script.push_str(t);
                    }
                }
                self.scripts.push(script);
                node.kind = DomNodeKind::Comment;
                node.children.clear();
                return Ok(());
            }
            if matches!(tag.as_str(), "p" | "span" | "div")
                && let Some(id) = attrs.iter().find(|a| a.name == "id" && !a.value.is_empty())
                && matches!(
                    node.children.as_slice(),
                    [] | [DomNode {
                        kind: DomNodeKind::Text(_),
                        ..
                    }]
                )
            {
                self.targets
                    .push((id.value.clone(), &mut node.children, node.line, depth + 1));
                return Ok(());
            }
        }
        for child in &mut node.children {
            self.collect(child, depth + 1)?;
        }
        Ok(())
    }
}

pub(super) fn execute(
    mut dom: ParsedDom,
    limits: &RenderLimits,
    cancel: &CancelToken,
) -> Result<ParsedDom, RenderError> {
    let mut template = Template::default();
    template.collect(&mut dom.root, 0)?;
    if template.scripts.is_empty() {
        return Ok(dom);
    }
    let deadline = Instant::now() + Duration::from_millis(250);
    let failed = || {
        error(
            ErrorCode::InvalidInput,
            "JavaScript execution failed or exceeded VM limits",
        )
    };
    let runtime = Runtime::new().map_err(|_| failed())?;
    runtime.set_memory_limit(16 * 1024 * 1024);
    runtime.set_max_stack_size(256 * 1024);
    let token = cancel.clone();
    runtime.set_interrupt_handler(Some(Box::new(move || {
        Instant::now() >= deadline || token.is_expired() || token.is_cancelled()
    })));
    let rejected = Rc::new(Cell::new(false));
    let flag = rejected.clone();
    runtime.set_host_promise_rejection_tracker(Some(Box::new(move |_, _, _, handled| {
        if !handled {
            flag.set(true);
        }
    })));
    let context = Context::full(&runtime).map_err(|_| failed())?;
    let outcome = context.with(|ctx| -> Result<(), RenderError> {
        // Pass strings as data, never interpolate HTML into executable source.
        let register: Function = ctx
            .eval(
                r#"(() => {
            const elements = new Map();
            const stringify = String;
            globalThis.document = Object.freeze({
                getElementById(id) { return elements.get(stringify(id)) ?? null; }
            });
            globalThis.Event = class Event {
                constructor(type) { this.type = stringify(type); }
            };
            globalThis.Date = undefined;
            Math.random = undefined;
            return (id, text) => {
                if (elements.has(id)) throw Error('Duplicate target');
                const listeners = new Map();
                const element = Object.freeze({
                    addEventListener(type, callback) {
                        if (arguments.length !== 2 || typeof callback !== 'function')
                            throw TypeError('Only local callbacks are supported');
                        type = stringify(type);
                        if (!listeners.has(type)) listeners.set(type, new Set());
                        listeners.get(type).add(callback);
                    },
                    dispatchEvent(event) {
                        if (!(event instanceof Event)) throw TypeError('Expected Event');
                        for (const listener of [...(listeners.get(event.type) ?? [])])
                            listener.call(element, event);
                        return true;
                    },
                    get textContent() { return text; },
                    set textContent(value) { text = value === null ? '' : stringify(value); }
                });
                elements.set(id, element);
                return element;
            };
        })()"#,
            )
            .map_err(|_| failed())?;
        let mut elements = Vec::new();
        for (id, children, _, _) in &template.targets {
            let text = match children.first() {
                Some(DomNode {
                    kind: DomNodeKind::Text(t),
                    ..
                }) => t.as_str(),
                _ => "",
            };
            let element: Object = register.call((id.as_str(), text)).map_err(|_| failed())?;
            elements.push(element);
        }
        for script in template.scripts {
            cancel.check(PipelineStage::Parsing)?;
            if Instant::now() >= deadline {
                return Err(failed());
            }
            ctx.eval::<(), _>(script).map_err(|_| failed())?;
            ctx.drain_jobs().map_err(|_| failed())?;
            if rejected.get() {
                return Err(failed());
            }
        }
        let mut remaining = limits.max_input_bytes;
        for ((_, children, line, depth), element) in template.targets.into_iter().zip(elements) {
            let value: String = element.get("textContent").map_err(|_| failed())?;
            remaining = remaining.checked_sub(value.len()).ok_or_else(|| {
                error(
                    ErrorCode::LimitExceeded,
                    "Scripted text exceeds input byte budget",
                )
            })?;
            if let Some(child) = children.first_mut() {
                child.kind = DomNodeKind::Text(value);
            } else if !value.is_empty() {
                if dom.node_count >= limits.max_dom_nodes || depth > limits.max_dom_depth {
                    return Err(error(
                        ErrorCode::LimitExceeded,
                        "Scripted text exceeds DOM limits",
                    ));
                }
                dom.node_count += 1;
                dom.max_depth = dom.max_depth.max(depth);
                children.push(DomNode {
                    kind: DomNodeKind::Text(value),
                    line,
                    children: Vec::new(),
                });
            }
        }
        Ok(())
    });
    cancel.check(PipelineStage::Parsing)?;
    if Instant::now() >= deadline {
        return Err(error(
            ErrorCode::DeadlineExceeded,
            "JavaScript execution deadline exceeded",
        ));
    }
    outcome?;
    Ok(dom)
}
