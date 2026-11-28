use mdshared_app::parts::{Note, parse as filing_plan};
use mdshared_md_core::{parse, rich::selection_html};

fn filed_heading(words: &str) -> String {
    // The fixtures contain no characters that need escaping inside this JSON string.
    let reply =
        format!(r#"{{"parts":[{{"from":1,"to":1,"note":0,"confidence":1,"heading":"{words}"}}]}}"#);
    let source = Note {
        name: "source.md",
        text: "file this",
        headings: &[],
    };
    let dest = Note {
        name: "destination.md",
        text: "",
        headings: &[],
    };
    let plan = filing_plan(reply.as_bytes(), source, &[dest]).unwrap();
    plan.compose_note(0).unwrap().unwrap().text
}

#[test]
fn a_filed_heading_parses_as_one_heading_with_literal_markdown_marks() {
    let words = "An *asterisk*, [a link](x), ![a picture](x), `<b>`, $x$ and #";
    // Leading and trailing '#' are stripped by heading cleaning; keep the final mark inside.
    let words = format!("{words} at the end");
    let doc = parse(&filed_heading(&words));
    assert_eq!(doc.headings.len(), 1);
    let h = &doc.headings[0];
    assert_eq!(h.level, 2);
    assert_eq!(doc.str(h.title), words);
    assert!(doc.links.is_empty() && doc.images.is_empty());
}

#[test]
fn the_heading_renders_shortcodes_literally_and_leaves_ordinary_colons_alone() {
    let words = "At 12:30 now: :rocket: :+1: and :smile::tada:";
    let markdown = filed_heading(words);
    let doc = parse(&markdown);
    assert_eq!(doc.headings.len(), 1);
    assert_eq!(doc.str(doc.headings[0].title), words);
    assert!(markdown.contains("12:30 now:"));
    assert_eq!(
        selection_html(&doc, 0, doc.text.len() as u32).unwrap(),
        format!("<h2>{words}</h2><p>file this</p>"),
    );
}
