use render_core::{RenderInput, RenderLimits, parse::parse_input, semantics::source_semantics};

fn collect<'a>(
    node: &'a render_core::semantics::SemanticNode,
    out: &mut Vec<&'a render_core::semantics::SemanticNode>,
) {
    out.push(node);
    for child in &node.children {
        collect(child, out);
    }
}

#[test]
fn preserves_source_roles_language_and_alt_states() {
    let html = r#"<html lang="pt-BR"><head><title>Hidden</title></head><body><h1>First</h1><p lang="es">Hola <span lang="">unknown</span></p><img alt=""><img><img alt="Chart"><table><tr><th>H</th><td>C</td></tr></table></body></html>"#;
    let dom = parse_input(
        &RenderInput::from_bytes(html.as_bytes()),
        &RenderLimits::default(),
    )
    .unwrap();
    let root = source_semantics(&dom);
    let mut nodes = Vec::new();
    collect(&root, &mut nodes);
    let roles: Vec<_> = nodes.iter().filter_map(|n| n.role).collect();
    assert_eq!(
        roles,
        [
            "Document", "H1", "P", "Figure", "Figure", "Figure", "Table", "TR", "TH", "TD"
        ]
    );
    let texts: Vec<_> = nodes.iter().filter_map(|n| n.text.as_deref()).collect();
    assert_eq!(texts, ["First", "Hola ", "unknown", "H", "C"]);
    assert_eq!(
        nodes
            .iter()
            .find(|n| n.text.as_deref() == Some("First"))
            .unwrap()
            .lang
            .as_deref(),
        Some("pt-BR")
    );
    assert_eq!(
        nodes
            .iter()
            .find(|n| n.text.as_deref() == Some("Hola "))
            .unwrap()
            .lang
            .as_deref(),
        Some("es")
    );
    assert_eq!(
        nodes
            .iter()
            .find(|n| n.text.as_deref() == Some("unknown"))
            .unwrap()
            .lang,
        None
    );
    let alts: Vec<_> = nodes
        .iter()
        .filter(|n| n.tag == "img")
        .map(|n| n.alt.as_deref())
        .collect();
    assert_eq!(alts, [Some(""), None, Some("Chart")]);
}

#[test]
fn no_language_or_semantics_are_invented_for_plain_text() {
    let dom = parse_input(&RenderInput::from_bytes(b"hello"), &RenderLimits::default()).unwrap();
    let root = source_semantics(&dom);
    let mut nodes = Vec::new();
    collect(&root, &mut nodes);
    let text = nodes
        .iter()
        .find(|n| n.text.as_deref() == Some("hello"))
        .unwrap();
    assert_eq!(text.lang, None);
    assert_eq!(text.role, None);
}

#[test]
fn source_order_and_document_language_survive_a_forced_page_break() {
    let html = r#"<html lang="en"><body><h1>Before</h1><p style="break-before: page">After</p></body></html>"#;
    let result = render_core::Engine::default()
        .render_debug(
            &RenderInput::from_bytes(html.as_bytes()),
            &render_core::RenderOptions::default(),
        )
        .unwrap();
    assert_eq!(result.artifacts.paginated.pages.len(), 2);
    assert_eq!(result.artifacts.display_list.lang.as_deref(), Some("en"));
    let root = source_semantics(&result.artifacts.parsed);
    let mut nodes = Vec::new();
    collect(&root, &mut nodes);
    let text: Vec<_> = nodes.iter().filter_map(|n| n.text.as_deref()).collect();
    assert_eq!(text, ["Before", "After"]);
    assert!(
        result
            .pdf
            .as_bytes()
            .windows(b"/Lang (en)".len())
            .any(|w| w == b"/Lang (en)")
    );
}
