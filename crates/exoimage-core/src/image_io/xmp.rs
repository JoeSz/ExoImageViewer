// XMP: the XML text in a file that most photo programs keep title, description, tags and rating in. Only the
// properties in question are cut out and put in anew; everything else stays letter for letter as it was.

use std::ops::Range;

use roxmltree::{Document, Node};

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const XML: &str = "http://www.w3.org/XML/1998/namespace";
const DC: &str = "http://purl.org/dc/elements/1.1/";
const BASIC: &str = "http://ns.adobe.com/xap/1.0/";

pub struct Property {
    prefix: &'static str,
    space: &'static str,
    name: &'static str,
}

pub const TITLE: Property = Property { prefix: "dc", space: DC, name: "title" };
pub const DESCRIPTION: Property = Property { prefix: "dc", space: DC, name: "description" };
pub const SUBJECT: Property = Property { prefix: "dc", space: DC, name: "subject" };
pub const CREATOR: Property = Property { prefix: "dc", space: DC, name: "creator" };
pub const RIGHTS: Property = Property { prefix: "dc", space: DC, name: "rights" };
pub const RATING: Property = Property { prefix: "xmp", space: BASIC, name: "Rating" };
/// Lightroom: "Places|Hungary|Budapest".
pub const HIERARCHICAL: Property =
    Property { prefix: "lr", space: "http://ns.adobe.com/lightroom/1.0/", name: "hierarchicalSubject" };
/// digiKam: "Places/Hungary/Budapest".
pub const TAGS_LIST: Property =
    Property { prefix: "digiKam", space: "http://www.digikam.org/ns/1.0/", name: "TagsList" };
const PHOTOSHOP: &str = "http://ns.adobe.com/photoshop/1.0/";
/// Town, region and country, as words.
pub const PLACE: [Property; 3] = [
    Property { prefix: "photoshop", space: PHOTOSHOP, name: "City" },
    Property { prefix: "photoshop", space: PHOTOSHOP, name: "State" },
    Property { prefix: "photoshop", space: PHOTOSHOP, name: "Country" },
];
/// How the picture came into being, as an address of the IPTC (".../screenCapture").
pub const SOURCE: Property = Property {
    prefix: "Iptc4xmpExt",
    space: "http://iptc.org/std/Iptc4xmpExt/2008-02-29/",
    name: "DigitalSourceType",
};
const GOOGLE_CAMERA: &str = "http://ns.google.com/photos/1.0/camera/";
/// The same for all pictures of a series; and "1" in the best one.
pub const SERIES: Property = Property { prefix: "GCamera", space: GOOGLE_CAMERA, name: "BurstID" };
pub const SERIES_BEST: Property = Property { prefix: "GCamera", space: GOOGLE_CAMERA, name: "BurstPrimary" };
/// Windows' own copy of the rating, in percent.
pub const WINDOWS_RATING: Property =
    Property { prefix: "MicrosoftPhoto", space: "http://ns.microsoft.com/photo/1.0/", name: "Rating" };

pub enum Value {
    /// The property goes.
    Nothing,
    Plain(String),
    /// One text for all languages; texts in other languages stay.
    Text(String),
    /// In any order.
    Bag(Vec<String>),
    /// In this order.
    Seq(Vec<String>),
}

/// The text of an XMP block (some programs end it with zeros). None: not UTF-8.
pub fn text(block: &[u8]) -> Option<&str> {
    let end = block.iter().rposition(|b| *b != 0).map_or(0, |last| last + 1);
    std::str::from_utf8(&block[..end]).ok()
}

/// All values of a property; the text for all languages first.
pub fn values(doc: &Document, property: &Property) -> Vec<String> {
    let mut found = Vec::new();
    for description in descriptions(doc) {
        let attributes = description.attributes();
        found.extend(
            attributes
                .filter(|a| is(property, a.namespace(), a.name()))
                .map(|a| a.value().trim().to_string()),
        );
        for element in description.children().filter(|n| is_element(property, n)) {
            let mut items = list_items(element);
            items.sort_by_key(|item| language(item) != Some("x-default"));
            if items.is_empty() {
                found.push(all_text(element));
            }
            found.extend(items.into_iter().map(all_text));
        }
    }
    found.retain(|value| !value.is_empty());
    found
}

/// The texts in other languages, as ("en", text). The text for all languages, written once more under its own language, is none.
pub fn translations(doc: &Document, property: &Property) -> Vec<(String, String)> {
    let main = values(doc, property).into_iter().next().unwrap_or_default();
    let elements = descriptions(doc).flat_map(|node| node.children()).filter(|n| is_element(property, n));
    let items = elements.flat_map(list_items).filter_map(|item| {
        let language = language(&item).filter(|language| *language != "x-default")?;
        Some((language.to_string(), all_text(item)))
    });
    items.filter(|(_, text)| !text.is_empty() && *text != main).collect()
}

/// The XMP text with other values. None: it cannot be read, or not be changed.
pub fn with(xmp: &str, changes: &[(&Property, Value)]) -> Option<String> {
    let doc = Document::parse(xmp).ok()?;
    let mut gone = Vec::new();
    let mut new = String::new();
    let rdf = rdf(&doc)?;
    let place = descriptions(&doc).next();
    let scope = place.unwrap_or(rdf);
    for (property, value) in changes {
        let mut others = String::new();
        for description in descriptions(&doc) {
            gone.extend(attribute_ranges(xmp, description, |space, name| is(property, space, name)));
            for element in description.children().filter(|n| is_element(property, n)) {
                gone.push(element.range());
                let items = list_items(element);
                let default = items.iter().find(|item| language(item) == Some("x-default"));
                let default = default.map(|item| all_text(*item));
                for item in items.iter().filter(|item| language(item).is_some_and(|l| l != "x-default")) {
                    // The same text again is no translation.
                    if Some(all_text(*item)) != default {
                        others.push_str(&xmp[item.range()]);
                    }
                }
            }
        }
        new.push_str(&element(scope, property, value, &others));
    }
    let rdf_name = tag_name(xmp, rdf);
    let prefix = rdf_name.split_once(':').map_or(String::new(), |(prefix, _)| format!("{prefix}:"));
    if place.is_none() {
        new = format!("<{prefix}Description {prefix}about=\"\">{new}</{prefix}Description>");
    }
    let new = insert(cut(xmp, gone, scope), new, tag_name(xmp, scope));
    // A text that no program can read any more must not get into a photo.
    Document::parse(&new).is_ok().then_some(new)
}

/// The XMP text without the properties `which` names (name space, name). None: it cannot be read.
pub fn without(xmp: &str, which: impl Fn(&str, &str) -> bool) -> Option<String> {
    let doc = Document::parse(xmp).ok()?;
    rdf(&doc)?;
    let which = |space: Option<&str>, name: &str| which(space.unwrap_or_default(), name);
    let mut gone = Vec::new();
    for description in descriptions(&doc) {
        gone.extend(attribute_ranges(xmp, description, which));
        let elements = description.children().filter(Node::is_element);
        gone.extend(
            elements.filter(|n| which(n.tag_name().namespace(), n.tag_name().name())).map(|n| n.range()),
        );
    }
    Some(cut(xmp, gone, doc.root_element()).text)
}

/// An XMP text without any property.
pub fn empty() -> String {
    format!(
        "<?xpacket begin=\"\u{FEFF}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\
         <rdf:RDF xmlns:rdf=\"{RDF}\"><rdf:Description rdf:about=\"\"></rdf:Description></rdf:RDF></x:xmpmeta>\n\
         <?xpacket end=\"w\"?>"
    )
}

/// Without the empty lines programs leave at the end for later changes (2 to 4 KB).
pub fn packed(xmp: &str) -> String {
    match xmp.rfind("<?xpacket end") {
        Some(end) => format!("{}\n{}", xmp[..end].trim_end(), &xmp[end..]),
        None => xmp.to_string(),
    }
}

fn is(property: &Property, space: Option<&str>, name: &str) -> bool {
    space == Some(property.space) && name == property.name
}

fn is_element(property: &Property, node: &Node) -> bool {
    node.is_element() && is(property, node.tag_name().namespace(), node.tag_name().name())
}

fn rdf<'a, 'i>(doc: &'a Document<'i>) -> Option<Node<'a, 'i>> {
    doc.descendants().find(|n| n.has_tag_name((RDF, "RDF")))
}

fn descriptions<'a, 'i>(doc: &'a Document<'i>) -> impl Iterator<Item = Node<'a, 'i>> {
    rdf(doc).into_iter().flat_map(|n| n.children()).filter(|n| n.has_tag_name((RDF, "Description")))
}

/// The entries of a list (Alt, Bag or Seq).
fn list_items<'a, 'i>(element: Node<'a, 'i>) -> Vec<Node<'a, 'i>> {
    let lists = element.children().filter(|n| {
        n.tag_name().namespace() == Some(RDF) && matches!(n.tag_name().name(), "Alt" | "Bag" | "Seq")
    });
    lists.flat_map(|list| list.children()).filter(|n| n.has_tag_name((RDF, "li"))).collect()
}

fn language<'a>(item: &Node<'a, '_>) -> Option<&'a str> {
    item.attribute((XML, "lang"))
}

fn all_text(node: Node) -> String {
    let texts = node.descendants().filter(Node::is_text).filter_map(|n| n.text());
    texts.collect::<String>().trim().to_string()
}

/// The attributes of a description that `which` names, with the space in front of them.
fn attribute_ranges<'x>(
    xmp: &'x str,
    description: Node<'x, '_>,
    which: impl Fn(Option<&str>, &str) -> bool + 'x,
) -> impl Iterator<Item = Range<usize>> + 'x {
    description.attributes().filter(move |a| which(a.namespace(), a.name())).map(|a| {
        let range = a.range();
        xmp[..range.start].trim_end().len()..range.end
    })
}

/// "rdf:Description" as written in the text.
fn tag_name<'x>(xmp: &'x str, node: Node) -> &'x str {
    let rest = &xmp[node.range().start + 1..];
    &rest[..rest.find(|c: char| c.is_whitespace() || matches!(c, '/' | '>')).unwrap_or(rest.len())]
}

struct Cut {
    text: String,
    /// Where the element that new properties go into ends.
    end: usize,
}

fn cut(xmp: &str, mut gone: Vec<Range<usize>>, scope: Node) -> Cut {
    gone.sort_by_key(|range| range.start);
    gone.dedup();
    let mut end = scope.range().end;
    let mut text = xmp.to_string();
    // From the end, so that the other positions stay right.
    for range in gone.into_iter().rev() {
        if range.end <= scope.range().end {
            end -= range.len();
        }
        text.replace_range(range, "");
    }
    Cut { text, end }
}

fn insert(Cut { mut text, end }: Cut, new: String, name: &str) -> String {
    if text[..end].ends_with("/>") {
        text.replace_range(end - 2..end, &format!(">{new}</{name}>"));
    } else if let Some(close) = text[..end].rfind("</") {
        text.insert_str(close, &new);
    }
    text
}

/// A property as XML. `others`: texts in other languages, as they were written.
fn element(scope: Node, property: &Property, value: &Value, others: &str) -> String {
    let declared = |prefix: &str, space: &str| {
        if scope.lookup_namespace_uri(Some(prefix)) == Some(space) {
            String::new()
        } else {
            format!(" xmlns:{prefix}=\"{space}\"")
        }
    };
    let name = format!("{}:{}", property.prefix, property.name);
    let own = declared(property.prefix, property.space);
    let rdf = declared("rdf", RDF);
    let list = |kind: &str, items: &[String]| {
        let items: String = items.iter().map(|item| format!("<rdf:li>{}</rdf:li>", escaped(item))).collect();
        format!("<{name}{own}{rdf}><rdf:{kind}>{items}</rdf:{kind}></{name}>")
    };
    match value {
        Value::Plain(text) if !text.is_empty() => format!("<{name}{own}>{}</{name}>", escaped(text)),
        Value::Text(text) if !text.is_empty() => format!(
            "<{name}{own}{rdf}><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li>{others}</rdf:Alt></{name}>",
            escaped(text)
        ),
        Value::Bag(items) if !items.is_empty() => list("Bag", items),
        Value::Seq(items) if !items.is_empty() => list("Seq", items),
        _ => String::new(),
    }
}

fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            // XML knows no other control characters.
            '\t' | '\n' => out.push(c),
            c if c.is_control() || matches!(c, '\u{FFFE}' | '\u{FFFF}') => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(xmp: &str, property: &Property) -> Vec<String> {
        values(&Document::parse(xmp).unwrap(), property)
    }

    #[test]
    fn new_text() {
        let tags = vec!["kutya".to_string(), "a & <b>".to_string()];
        let changes = [
            (&TITLE, Value::Text("Cím \"1\"\u{1}".into())),
            (&SUBJECT, Value::Bag(tags.clone())),
            (&RATING, Value::Plain("4".into())),
            (&CREATOR, Value::Seq(vec!["Joe".into()])),
        ];
        let xmp = with(&empty(), &changes).unwrap();
        assert_eq!(one(&xmp, &TITLE), ["Cím \"1\""]);
        assert_eq!(one(&xmp, &SUBJECT), tags);
        assert_eq!(one(&xmp, &RATING), ["4"]);
        assert_eq!(one(&xmp, &CREATOR), ["Joe"]);
        // And all gone again: nothing is left behind.
        let none = [&TITLE, &SUBJECT, &RATING, &CREATOR].map(|p| (p, Value::Nothing));
        assert_eq!(with(&xmp, &none).unwrap(), empty());
    }

    #[test]
    fn everything_else_stays() {
        let old = format!(
            r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><r:RDF xmlns:r="{RDF}">
 <r:Description r:about="" xmlns:xmp="{BASIC}" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"
   xmp:Rating="2" crs:Exposure2012="+0.35"/>
 <r:Description r:about="" xmlns:dc="{DC}"><!-- note -->
  <dc:title><r:Alt><r:li xml:lang="hu">Kutya</r:li><r:li xml:lang="x-default">Dog</r:li><r:li xml:lang="en">Dog</r:li></r:Alt></dc:title>
  <dc:format>image/jpeg</dc:format>
 </r:Description></r:RDF></x:xmpmeta>"#
        );
        assert_eq!(one(&old, &TITLE), ["Dog", "Kutya", "Dog"]);
        let new =
            with(&old, &[(&TITLE, Value::Text("Hund".into())), (&RATING, Value::Plain("5".into()))]).unwrap();
        // The translation stays, the copy of the old text does not.
        assert_eq!(one(&new, &TITLE), ["Hund", "Kutya"]);
        assert_eq!(one(&new, &RATING), ["5"]);
        for kept in ["crs:Exposure2012=\"+0.35\"", "<!-- note -->", "<dc:format>image/jpeg</dc:format>"] {
            assert!(new.contains(kept), "{new}");
        }
        let less = without(&new, |space, name| space == DC && name == "format").unwrap();
        assert!(!less.contains("image/jpeg") && less.contains("Hund"));
        assert!(with("<x", &[]).is_none() && with("<x/>", &[]).is_none());
        // A translation with a name that is not known where it would go: rather no change than a broken text.
        let odd = format!(
            r#"<r:RDF xmlns:r="{RDF}"><r:Description/><r:Description xmlns:dc="{DC}" xmlns:q="urn:q"><dc:title><r:Alt><r:li
            xml:lang="hu" q:by="x">Kutya</r:li></r:Alt></dc:title></r:Description></r:RDF>"#
        );
        assert!(with(&odd, &[(&TITLE, Value::Text("Hund".into()))]).is_none());
        // Without any description.
        let bare = format!(r#"<r:RDF xmlns:r="{RDF}"/>"#);
        let new = with(&bare, &[(&TITLE, Value::Text("Hund".into()))]).unwrap();
        assert_eq!(one(&new, &TITLE), ["Hund"]);
    }

    #[test]
    fn padding() {
        let padded = format!("<a/>{}<?xpacket end=\"w\"?>", " \n".repeat(1000));
        assert_eq!(packed(&padded), "<a/>\n<?xpacket end=\"w\"?>");
        assert_eq!(text(b"<a/>\0\0"), Some("<a/>"));
    }
}
