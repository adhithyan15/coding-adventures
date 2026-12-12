use std::error::Error;
use std::fmt;

use super::{HtmlDocument, HtmlNode, HtmlNodeKind, NodeId, append_node, append_text, is_space};

/// Malformed input in the bounded HTML 2.0 paragraph profile.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Html2ParagraphsError {
    /// Input is outside the supported P/H1 syntax or transition rules.
    InvalidMarkup,
    /// An internal arena reference or element invariant was violated.
    InvalidTreeState,
}

impl fmt::Display for Html2ParagraphsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidMarkup => f.write_str("invalid HTML 2.0 paragraph markup"),
            Self::InvalidTreeState => f.write_str("invalid HTML 2.0 paragraph tree state"),
        }
    }
}

impl Error for Html2ParagraphsError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Html2ParagraphTag {
    PStart,
    PEnd,
    H1Start,
    H1End,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Html2ParagraphOpen {
    P(NodeId),
    H1(NodeId),
}

fn html2_paragraph_tag_at(source: &[u8], start: usize) -> Option<(Html2ParagraphTag, usize)> {
    let tail = source.get(start..)?;
    let candidates: &[(&[u8], Html2ParagraphTag)] = &[
        (b"<P>", Html2ParagraphTag::PStart),
        (b"</P>", Html2ParagraphTag::PEnd),
        (b"<H1>", Html2ParagraphTag::H1Start),
        (b"</H1>", Html2ParagraphTag::H1End),
    ];
    candidates.iter().find_map(|(needle, tag)| {
        tail.get(..needle.len())
            .filter(|candidate| candidate.eq_ignore_ascii_case(needle))
            .map(|_| (*tag, start + needle.len()))
    })
}

fn html2_paragraph_text(
    document: &mut HtmlDocument,
    open: Option<Html2ParagraphOpen>,
    text: &str,
) -> bool {
    match open {
        Some(Html2ParagraphOpen::P(id) | Html2ParagraphOpen::H1(id)) => {
            append_text(document, &[id], text, true);
            true
        }
        None => text.bytes().all(is_space),
    }
}

fn html2_paragraph_element(document: &mut HtmlDocument, tag: &str) -> NodeId {
    append_node(
        document,
        &[],
        HtmlNode {
            kind: HtmlNodeKind::Element {
                tag: tag.to_owned(),
                attributes: Vec::new(),
                children: Vec::new(),
            },
        },
    )
}

fn html2_paragraph_arena_is_valid(document: &HtmlDocument) -> bool {
    document.roots.iter().all(|id| {
        *id < document.nodes.len()
            && matches!(document.nodes[*id].kind, HtmlNodeKind::Element { .. })
    }) && document.nodes.iter().all(|node| match &node.kind {
        HtmlNodeKind::Text(_) => true,
        HtmlNodeKind::Element {
            tag,
            attributes,
            children,
        } => {
            matches!(tag.as_str(), "p" | "h1")
                && attributes.is_empty()
                && children.iter().all(|id| {
                    *id < document.nodes.len()
                        && matches!(document.nodes[*id].kind, HtmlNodeKind::Text(_))
                })
        }
    })
}

/// Parse the bounded HTML 2.0 P/H1 text profile into the crate's flat arena.
pub fn parse_html2_paragraphs_1995(input: &str) -> Result<HtmlDocument, Html2ParagraphsError> {
    let source = input.replace("\r\n", "\n");
    let bytes = source.as_bytes();
    let mut document = HtmlDocument::default();
    let mut open = None;
    let mut cursor = 0;

    while cursor < bytes.len() {
        let Some(relative) = bytes[cursor..].iter().position(|byte| *byte == b'<') else {
            break;
        };
        let start = cursor + relative;
        if !html2_paragraph_text(&mut document, open, &source[cursor..start]) {
            return Err(Html2ParagraphsError::InvalidMarkup);
        }

        let Some((tag, end)) = html2_paragraph_tag_at(bytes, start) else {
            return Err(Html2ParagraphsError::InvalidMarkup);
        };
        match tag {
            Html2ParagraphTag::PStart => match open {
                Some(Html2ParagraphOpen::H1(_)) => {
                    return Err(Html2ParagraphsError::InvalidMarkup);
                }
                _ => {
                    let id = html2_paragraph_element(&mut document, "p");
                    open = Some(Html2ParagraphOpen::P(id));
                }
            },
            Html2ParagraphTag::PEnd => match open {
                Some(Html2ParagraphOpen::P(_)) => open = None,
                _ => return Err(Html2ParagraphsError::InvalidMarkup),
            },
            Html2ParagraphTag::H1Start => match open {
                Some(Html2ParagraphOpen::H1(_)) => {
                    return Err(Html2ParagraphsError::InvalidMarkup);
                }
                _ => {
                    let id = html2_paragraph_element(&mut document, "h1");
                    open = Some(Html2ParagraphOpen::H1(id));
                }
            },
            Html2ParagraphTag::H1End => match open {
                Some(Html2ParagraphOpen::H1(_)) => open = None,
                _ => return Err(Html2ParagraphsError::InvalidMarkup),
            },
        }
        cursor = end;
    }

    if !html2_paragraph_text(&mut document, open, &source[cursor..]) {
        return Err(Html2ParagraphsError::InvalidMarkup);
    }
    if matches!(open, Some(Html2ParagraphOpen::H1(_))) {
        return Err(Html2ParagraphsError::InvalidMarkup);
    }
    if html2_paragraph_arena_is_valid(&document) {
        Ok(document)
    } else {
        Err(Html2ParagraphsError::InvalidTreeState)
    }
}
