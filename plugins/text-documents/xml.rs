// XML as a tree: enough for the descriptions in archives and for documents that are XML themselves.

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

/// More levels are no document.
const DEEPEST: usize = 400;

#[derive(Debug, Default, PartialEq)]
pub struct Node {
    /// Without the part before the colon.
    pub name: String,
    attributes: Vec<(String, String)>,
    pub children: Vec<Child>,
}

#[derive(Debug, PartialEq)]
pub enum Child {
    Node(Node),
    Text(String),
}

fn node_of(start: &BytesStart) -> Node {
    let mut all = start.attributes();
    let attributes = all.with_checks(false).flatten().map(|attribute| {
        let raw = attribute.value.to_string();
        let value = quick_xml::escape::unescape(&raw).map(|value| value.into_owned()).unwrap_or(raw);
        (attribute.key.local_name().as_ref().to_string(), value)
    });
    Node {
        attributes: attributes.collect(),
        name: start.local_name().as_ref().to_string(),
        children: Vec::new(),
    }
}

/// The outermost element. A damaged end is left out.
pub fn read(text: &str) -> Option<Node> {
    let mut reader = Reader::from_str(text);
    reader.config_mut().check_end_names = false;
    let mut open = vec![Node::default()];
    let add = |open: &mut Vec<Node>, child: Child| {
        if let Some(node) = open.last_mut() {
            match (node.children.last_mut(), child) {
                (Some(Child::Text(before)), Child::Text(more)) => before.push_str(&more),
                (_, child) => node.children.push(child),
            }
        }
    };
    loop {
        match reader.read_event() {
            Ok(Event::Start(start)) if open.len() < DEEPEST => open.push(node_of(&start)),
            Ok(Event::Start(_)) => return None,
            Ok(Event::Empty(start)) => add(&mut open, Child::Node(node_of(&start))),
            Ok(Event::End(_)) if open.len() > 1 => {
                if let Some(node) = open.pop() {
                    add(&mut open, Child::Node(node));
                }
            }
            Ok(Event::Text(text)) => {
                let raw = text.to_string();
                let text = quick_xml::escape::unescape(&raw).map(|text| text.into_owned()).unwrap_or(raw);
                add(&mut open, Child::Text(text));
            }
            Ok(Event::CData(text)) => add(&mut open, Child::Text(text.to_string())),
            Ok(Event::GeneralRef(name)) => {
                let raw = format!("&{};", &*name);
                let text = quick_xml::escape::unescape(&raw).map(|text| text.into_owned());
                // (A name of HTML in XML, such as a space that is not broken.)
                let text = text.unwrap_or_else(|_| if raw == "&nbsp;" { "\u{a0}".into() } else { raw });
                add(&mut open, Child::Text(text));
            }
            Ok(Event::Eof) | Err(_) => break,
            Ok(_) => {}
        }
    }
    while open.len() > 1 {
        if let Some(node) = open.pop() {
            add(&mut open, Child::Node(node));
        }
    }
    open.pop()?.children.into_iter().find_map(|child| match child {
        Child::Node(node) => Some(node),
        Child::Text(_) => None,
    })
}

impl Node {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.attributes.iter().find(|(known, _)| known == name).map(|(_, value)| value.as_str())
    }

    pub fn nodes(&self) -> impl Iterator<Item = &Node> {
        self.children.iter().filter_map(|child| match child {
            Child::Node(node) => Some(node),
            Child::Text(_) => None,
        })
    }

    /// The first one with this name, at any depth.
    pub fn find(&self, name: &str) -> Option<&Node> {
        self.nodes().find_map(|node| if node.name == name { Some(node) } else { node.find(name) })
    }

    /// All with this name, at any depth.
    pub fn all<'a>(&'a self, name: &str, found: &mut Vec<&'a Node>) {
        for node in self.nodes() {
            if node.name == name {
                found.push(node);
            }
            node.all(name, found);
        }
    }

    pub fn text(&self) -> String {
        self.children
            .iter()
            .map(|child| match child {
                Child::Node(node) => node.text(),
                Child::Text(text) => text.clone(),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tree_is_read() {
        let root = read(
            "<?xml version=\"1.0\"?><a:x b:c=\"1 &amp; 2\"><y/>ő &lt;&#65;&nbsp;<z><y k='v'/></z></a:x>",
        )
        .unwrap();
        assert_eq!((root.name.as_str(), root.get("c")), ("x", Some("1 & 2")));
        assert_eq!(root.text(), "ő <A\u{a0}");
        let mut found = Vec::new();
        root.all("y", &mut found);
        assert_eq!((found.len(), found[1].get("k")), (2, Some("v")));
        // Not closed, empty, endless.
        assert_eq!(read("<a><b>x").unwrap().text(), "x");
        assert!(read("").is_none() && read(&"<a>".repeat(5000)).is_none());
    }
}
