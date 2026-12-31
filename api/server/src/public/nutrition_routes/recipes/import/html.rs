//! Build a small tree from a page or a text value, within a fixed budget.
use super::Error;
use html5ever::{
    QualName, TokenizerResult, driver,
    interface::{Tracer, TreeSink},
    ns,
    tendril::StrTendril,
    tokenizer::{
        BufferQueue, CharacterTokens, NullCharacterToken, ParseError, TagToken, Token, TokenSink,
        TokenSinkResult, Tokenizer, TokenizerOpts,
    },
    tree_builder::TreeBuilder,
};
use scraper::{Html, HtmlTreeSink};
use std::{
    cell::{Cell, RefCell},
    mem,
    time::Instant,
};

struct Limits {
    /// About as many as an ordinary page has at the limit on tags.
    nodes: usize,
    /// One step of the tree builder may look at every element that is still
    /// open, so this bounds the longest time between two looks at the clock.
    /// Browsers stop nesting at 512.
    open: usize,
}
const PAGE: Limits = Limits {
    nodes: 60_000,
    open: 2000,
};
/// The same for one text value.
const TEXT: Limits = Limits {
    nodes: 5000,
    open: 2000,
};
/// How much is read between two looks at the clock.
const CHUNK: usize = 1024;

type Node = <HtmlTreeSink as TreeSink>::Handle;

/// Stands between the tokenizer and the tree. It drops the attributes that
/// neither the importer nor the tree builder reads, joins the text between two
/// tags, and forwards nothing once the budget is spent.
struct Bounded {
    tree: TreeBuilder<Node, HtmlTreeSink>,
    limits: Limits,
    until: Instant,
    spent: Cell<Option<Error>>,
    /// Text that the tree does not have yet: from one chunk, or a longer name
    /// after an ampersand that turned out to be plain text.
    text: RefCell<StrTendril>,
    /// The tree had a null character since the last tag. In HTML it ignores
    /// any more of them, so they need not divide the text.
    null: Cell<bool>,
    /// Look at the open elements again at this number of nodes.
    recount: Cell<usize>,
    #[cfg(test)]
    steps: Cell<usize>,
}
#[derive(Default)]
struct Open(Cell<usize>);
impl Tracer for Open {
    type Handle = Node;
    fn trace_handle(&self, _: &Node) {
        self.0.set(self.0.get() + 1);
    }
}
impl Bounded {
    fn count(&self) -> usize {
        self.tree.sink.0.borrow().tree.nodes().len()
    }
    /// Whether too many elements are open, or closed but with formatting that
    /// the tree builder still has to repeat.
    fn nested(&self, nodes: usize) -> bool {
        if nodes < self.recount.get() {
            return false;
        }
        let open = Open::default();
        self.tree.trace_handles(&open);
        let open = open.0.get();
        // A new node adds at most one element to each of the two lists.
        let room = self.limits.open.saturating_sub(open) / 2;
        self.recount.set(nodes + room.max(1));
        open > self.limits.open
    }
    fn check(&self) -> Result<(), Error> {
        if self.spent.get().is_none() {
            let nodes = self.count();
            if nodes > self.limits.nodes || self.nested(nodes) {
                self.spent.set(Some(Error::TooLarge));
            } else if Instant::now() > self.until {
                self.spent.set(Some(Error::Slow));
            }
        }
        self.spent.get().map_or(Ok(()), Err)
    }
    fn forward(&self, token: Token, line: u64) -> TokenSinkResult<Node> {
        if self.check().is_err() {
            return TokenSinkResult::Continue;
        }
        #[cfg(test)]
        self.steps.set(self.steps.get() + 1);
        self.tree.process_token(token, line)
    }
    fn flush(&self, line: u64) {
        let text = self.text.take();
        if !text.is_empty() {
            // Text never asks the tokenizer for anything.
            let _ = self.forward(CharacterTokens(text), line);
        }
    }
}
impl TokenSink for Bounded {
    type Handle = Node;
    fn process_token(&self, mut token: Token, line: u64) -> TokenSinkResult<Node> {
        match &mut token {
            CharacterTokens(more) => {
                let mut text = self.text.borrow_mut();
                if text.is_empty() {
                    *text = mem::take(more);
                } else {
                    text.push_tendril(more);
                }
                return TokenSinkResult::Continue;
            }
            // The tree has no use for errors, except right after a tag.
            ParseError(_) if !self.text.borrow().is_empty() => return TokenSinkResult::Continue,
            ParseError(_) => {}
            NullCharacterToken => {
                let html = !self
                    .tree
                    .adjusted_current_node_present_but_not_in_html_namespace();
                if self.null.replace(true) && html {
                    return TokenSinkResult::Continue;
                }
            }
            TagToken(tag) => {
                self.null.set(false);
                tag.attrs.retain(|a| {
                    matches!(
                        &*a.name.local,
                        "content"
                            | "datetime"
                            | "href"
                            | "itemprop"
                            | "itemscope"
                            | "itemtype"
                            | "property"
                            | "src"
                            | "type"
                            | "value"
                            // The tree builder reads these inside SVG and MathML.
                            | "color"
                            | "encoding"
                            | "face"
                            | "size"
                    )
                });
            }
            _ => self.null.set(false),
        }
        self.flush(line);
        self.forward(token, line)
    }
    fn end(&self) {
        self.tree.end();
    }
    fn adjusted_current_node_present_but_not_in_html_namespace(&self) -> bool {
        // The text decides which element is the current one.
        self.flush(1);
        self.tree
            .adjusted_current_node_present_but_not_in_html_namespace()
    }
}

pub(super) fn page(html: &str, until: Instant) -> Result<Html, Error> {
    let sink = HtmlTreeSink::new(Html::new_document());
    let parser = driver::parse_document(sink, Default::default());
    finish(read(html, parser.tokenizer.sink, PAGE, until))
}
pub(super) fn text(html: &str, until: Instant) -> Result<Html, Error> {
    let sink = HtmlTreeSink::new(Html::new_fragment());
    let body = QualName::new(None, ns!(html), "body".into());
    let parser = driver::parse_fragment(sink, Default::default(), body, vec![], false);
    finish(read(html, parser.tokenizer.sink, TEXT, until))
}
fn read(
    mut html: &str,
    tree: TreeBuilder<Node, HtmlTreeSink>,
    limits: Limits,
    until: Instant,
) -> Bounded {
    let sink = Bounded {
        tree,
        limits,
        until,
        spent: Cell::new(None),
        text: RefCell::default(),
        null: Cell::new(false),
        recount: Cell::new(0),
        #[cfg(test)]
        steps: Cell::new(0),
    };
    // The tokenizer would drop a byte order mark at the start of every chunk.
    // Only the one at the start of the page is no text.
    html = html.strip_prefix('\u{feff}').unwrap_or(html);
    let options = TokenizerOpts {
        discard_bom: false,
        ..Default::default()
    };
    let tokenizer = Tokenizer::new(sink, options);
    let input = BufferQueue::default();
    while !html.is_empty() {
        let (chunk, rest) = html.split_at(html.floor_char_boundary(CHUNK));
        html = rest;
        input.push_back(StrTendril::from_slice(chunk));
        while let TokenizerResult::Script(_) = tokenizer.feed(&input) {}
        tokenizer.sink.flush(1);
        if tokenizer.sink.check().is_err() {
            return tokenizer.sink;
        }
    }
    tokenizer.end();
    tokenizer.sink
}
fn finish(read: Bounded) -> Result<Html, Error> {
    read.check()?;
    Ok(read.tree.sink.finish())
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn limited(html: &str, limits: Limits) -> Bounded {
        let sink = HtmlTreeSink::new(Html::new_document());
        let parser = driver::parse_document(sink, Default::default());
        let until = Instant::now() + Duration::from_secs(60);
        read(html, parser.tokenizer.sink, limits, until)
    }
    #[test]
    fn node_limit() {
        // The document, html, head and body, then two nodes for each item.
        let html = "<li>text".repeat(500);
        let read = |nodes| {
            let done = limited(&html, Limits { nodes, ..PAGE });
            (done.count(), done.check().err())
        };
        assert!(matches!(read(1004), (1004, None)));
        assert!(matches!(read(1003), (1004, Some(Error::TooLarge))));
        // Nothing is added once the limit is passed.
        assert!(matches!(read(100), (101, Some(Error::TooLarge))));
    }
    #[test]
    fn nesting_limit() {
        // The document, html, head, body and the lists. The head stays known.
        let html = |depth| format!("{}{}", "<ul>".repeat(depth), "</ul>".repeat(depth));
        let error = |html: &str| limited(html, Limits { open: 14, ..PAGE }).check().err();
        assert!(error(&html(10).repeat(20)).is_none());
        assert!(matches!(error(&html(11)), Some(Error::TooLarge)));
    }
    #[test]
    fn text_between_tags_is_one_step() {
        // Each chunk of 1024 bytes adds a step, and a null character divides
        // the text once.
        let steps = |line: &str| {
            let html = format!("<pre>{}</pre>", line.repeat(4 * CHUNK / line.len()));
            limited(&html, PAGE).steps.get()
        };
        for line in ["text\n", "text &amp; ", "\n", "text\0"] {
            let steps = steps(line);
            assert!(steps <= 20, "{steps} steps for {line:?}");
        }
    }
    #[test]
    fn joined_text_does_not_change_the_page() {
        let until = Instant::now() + Duration::from_secs(60);
        for html in [
            " \n\0 \n<title>a\nb</title>\0\n<p>c\0d\n\0e",
            "<pre>\n\na\n</pre><pre>\0\nb</pre><pre>&#10;c</pre><textarea>\n\nd</textarea>",
            "<table>\n<tr>\n\0\n<td>a\nb</td>\0 c\n</tr>\nd\n</table>\ne",
            "<svg>a\0\0b\n<title>c\0\0d</title><![CDATA[e\nf]]></svg><![CDATA[g]]>",
            "<svg><font size=1>a</font><font>b</font></svg>",
            "<math><annotation-xml encoding=text/html><p>a</annotation-xml></math>",
            "<select>\na\0b\n<option>c\n</select><frameset>\nd",
        ] {
            let whole = Html::parse_document(html).html();
            assert_eq!(page(html, until).unwrap().html(), whole);
        }
    }
    #[test]
    fn time_limit() {
        let past = Instant::now() - Duration::from_millis(1);
        assert!(matches!(page("<p>text", past), Err(Error::Slow)));
        assert!(matches!(text("<p>text", past), Err(Error::Slow)));
    }
    #[test]
    fn unread_attributes_are_dropped() {
        let until = Instant::now() + Duration::from_secs(60);
        let doc = page(
            "<p class=a itemprop=name data-x=1 CONTENT='b &amp; c'>text",
            until,
        )
        .unwrap();
        let p = doc
            .tree
            .values()
            .filter_map(|node| node.as_element())
            .find(|e| e.name() == "p")
            .unwrap();
        let mut attributes = p.attrs().collect::<Vec<_>>();
        attributes.sort_unstable();
        assert_eq!(attributes, [("content", "b & c"), ("itemprop", "name")]);
    }
    #[test]
    fn chunks_do_not_change_the_page() {
        let until = Instant::now() + Duration::from_secs(60);
        // Move every kind of token across the end of a chunk.
        let tail = "é&frac12;<!-- é --><a href='/é?a&amp;b'>é</a><script>'</i>é'</script>\r\n<br/>";
        for pad in CHUNK - tail.len()..=CHUNK {
            let html = format!("{}{}", "x".repeat(pad), tail.repeat(2));
            let whole = Html::parse_document(&html).html();
            assert_eq!(page(&html, until).unwrap().html(), whole);
        }
    }
    #[test]
    fn only_a_leading_byte_order_mark_is_dropped() {
        let until = Instant::now() + Duration::from_secs(60);
        for before in ["", "\u{feff}", "\u{feff}\u{feff}"] {
            for pad in CHUNK - 8..=CHUNK {
                let html = format!("{before}{}\u{feff}text", "x".repeat(pad));
                let whole = Html::parse_document(&html).html();
                assert!(whole.contains("x\u{feff}text"));
                assert_eq!(page(&html, until).unwrap().html(), whole);
                let part = Html::parse_fragment(&html).html();
                assert_eq!(super::text(&html, until).unwrap().html(), part);
            }
        }
    }
}
