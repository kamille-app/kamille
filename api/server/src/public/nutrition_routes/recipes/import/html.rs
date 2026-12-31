//! Build a small tree from a page or a text value, within a fixed budget.
use super::Error;
use html5ever::{
    QualName, TokenizerResult, driver,
    interface::TreeSink,
    ns,
    tendril::StrTendril,
    tokenizer::{BufferQueue, TagToken, Token, TokenSink, TokenSinkResult, Tokenizer},
    tree_builder::TreeBuilder,
};
use scraper::{Html, HtmlTreeSink};
use std::{cell::Cell, time::Instant};

/// Ordinary pages within the limit on tags stay well below this.
const PAGE_NODES: usize = 120_000;
/// The same for one text value.
const TEXT_NODES: usize = 5000;
/// How much is read between two looks at the clock.
const CHUNK: usize = 1024;

type Node = <HtmlTreeSink as TreeSink>::Handle;

/// Stands between the tokenizer and the tree. It drops the attributes that the
/// importer does not read, and forwards nothing once the budget is spent.
struct Bounded {
    tree: TreeBuilder<Node, HtmlTreeSink>,
    nodes: usize,
    until: Instant,
    spent: Cell<Option<Error>>,
}
impl Bounded {
    fn count(&self) -> usize {
        self.tree.sink.0.borrow().tree.nodes().len()
    }
    fn check(&self) -> Result<(), Error> {
        if self.spent.get().is_none() {
            if self.count() > self.nodes {
                self.spent.set(Some(Error::TooLarge));
            } else if Instant::now() > self.until {
                self.spent.set(Some(Error::Slow));
            }
        }
        self.spent.get().map_or(Ok(()), Err)
    }
}
impl TokenSink for Bounded {
    type Handle = Node;
    fn process_token(&self, mut token: Token, line: u64) -> TokenSinkResult<Node> {
        if self.check().is_err() {
            return TokenSinkResult::Continue;
        }
        if let TagToken(tag) = &mut token {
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
                )
            });
        }
        self.tree.process_token(token, line)
    }
    fn end(&self) {
        self.tree.end();
    }
    fn adjusted_current_node_present_but_not_in_html_namespace(&self) -> bool {
        self.tree
            .adjusted_current_node_present_but_not_in_html_namespace()
    }
}

pub(super) fn page(html: &str, until: Instant) -> Result<Html, Error> {
    let sink = HtmlTreeSink::new(Html::new_document());
    let parser = driver::parse_document(sink, Default::default());
    finish(read(html, parser.tokenizer.sink, PAGE_NODES, until))
}
pub(super) fn text(html: &str, until: Instant) -> Result<Html, Error> {
    let sink = HtmlTreeSink::new(Html::new_fragment());
    let body = QualName::new(None, ns!(html), "body".into());
    let parser = driver::parse_fragment(sink, Default::default(), body, vec![], false);
    finish(read(html, parser.tokenizer.sink, TEXT_NODES, until))
}
fn read(
    mut html: &str,
    tree: TreeBuilder<Node, HtmlTreeSink>,
    nodes: usize,
    until: Instant,
) -> Bounded {
    let sink = Bounded {
        tree,
        nodes,
        until,
        spent: Cell::new(None),
    };
    let tokenizer = Tokenizer::new(sink, Default::default());
    let input = BufferQueue::default();
    while !html.is_empty() {
        let (chunk, rest) = html.split_at(html.floor_char_boundary(CHUNK));
        html = rest;
        input.push_back(StrTendril::from_slice(chunk));
        while let TokenizerResult::Script(_) = tokenizer.feed(&input) {}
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

    fn count(html: &str, nodes: usize) -> (usize, Option<Error>) {
        let sink = HtmlTreeSink::new(Html::new_document());
        let parser = driver::parse_document(sink, Default::default());
        let until = Instant::now() + Duration::from_secs(60);
        let done = read(html, parser.tokenizer.sink, nodes, until);
        (done.count(), done.check().err())
    }
    #[test]
    fn node_limit() {
        // The document, html, head and body, then one node for each element.
        let html = "<i></i>".repeat(5000);
        assert!(matches!(count(&html, 5004), (5004, None)));
        assert!(matches!(count(&html, 5003), (5004, Some(Error::TooLarge))));
        // Nothing is added once the limit is passed.
        assert!(matches!(count(&html, 100), (101, Some(Error::TooLarge))));
    }
    #[test]
    fn one_step_past_the_limit_is_small() {
        let open = (0..20)
            .map(|i| format!("<b itemprop={i}>"))
            .collect::<String>();
        let html = format!("<p>{open}{}", "<p>text".repeat(200));
        let (nodes, error) = count(&html, 500);
        assert!(matches!(error, Some(Error::TooLarge)));
        assert!((501..=521).contains(&nodes), "{nodes}");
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
}
