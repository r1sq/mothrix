// SPDX-License-Identifier: MPL-2.0

//! Builds mothrix's website: the landing page (`site/home.html`), the
//! documentation (the `docs/*.md` that [`PAGES`] names) and a page for
//! addresses that lead nowhere (`site/404.html`), each put into
//! `site/layout.html`, with the stylesheet, the logo and the screenshots.
//! What comes out is a folder of plain files; GitHub Pages serves it
//! (`.github/workflows/pages.yml`).
//!
//! ```text
//! cargo run -p mothrix-site [-- OUT]        (OUT: target/site)
//! ```
//!
//! Every page lies at the top of OUT and links relatively, so the site
//! works under any path (`r1sq.github.io/mothrix/`, or a domain of its
//! own). Only the 404 page, which the server shows at any address, needs
//! to know that path: `SITE_BASE` (`/mothrix`, the default, or empty on a
//! domain of its own; the workflow hands in what Pages says). A link from one document to another becomes a link between
//! their pages; one to any other file of the repository goes to that file
//! on GitHub. A link to a file that is not there, or to a heading that a
//! page does not have, fails the build, and a test builds the site.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

use pulldown_cmark::{CowStr, Event, HeadingLevel, Options, Parser, Tag, TagEnd, html};

const REPO: &str = "https://github.com/r1sq/mothrix";

/// The documents that become pages, in the menu's order: the file in
/// `docs/` (without `.md`) and its name in the menu.
const PAGES: &[(&str, &str)] = &[
    ("install", "Install"),
    ("usage", "Usage"),
    ("features", "Features"),
    ("configuration", "Configuration"),
    ("updates", "Updates"),
    ("ios", "iPhone"),
    ("desktop", "Desktop"),
];

/// Files taken over as they are: where they are in the repository, and
/// where they go in the site.
const COPIED: &[(&str, &str)] = &[
    ("site/style.css", "style.css"),
    ("assets/mothrix-logo-512.png", "img/logo.png"),
    ("assets/mothrix-128.png", "img/icon.png"),
];

/// Folders whose files are taken over, to the same place relative to the
/// pages as relative to the documents.
const COPIED_DIRS: &[(&str, &str)] = &[("docs/screenshots", "screenshots")];

/// Where the site lies on its server, when `SITE_BASE` does not say.
const BASE: &str = "/mothrix";

/// The landing page's description, for search engines and link previews.
const TAGLINE: &str =
    "A Matrix client for the terminal, the desktop and the iPhone, written in Rust.";

/// Marks a folder as one this program built, so that building again may
/// empty it first (and never a folder of something else).
const MARK: &str = ".mothrix-site";

/// The site: each file's path in it, and what it holds.
type Files = BTreeMap<String, Vec<u8>>;

fn main() -> ExitCode {
    let root = repo_root();
    let out = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("target/site"));
    let base = std::env::var("SITE_BASE").unwrap_or_else(|_| BASE.to_owned());
    match build(&root, &base).and_then(|files| write(&out, &files)) {
        Ok(count) => {
            println!("{count} files in {}", out.display());
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("mothrix-site: {error}");
            ExitCode::FAILURE
        }
    }
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Every file of the site, made from the repository at `root`, for a
/// server that has it at `base` (a path, "" for its top).
fn build(root: &Path, base: &str) -> Result<Files, String> {
    let layout = read(root, "site/layout.html")?;
    let docs = PAGES
        .iter()
        .map(|(name, _)| Doc::render(root, name, &read(root, &format!("docs/{name}.md"))?))
        .collect::<Result<Vec<_>, _>>()?;
    check_fragments(&docs)?;

    let mut files = Files::new();
    let home = read(root, "site/home.html")?;
    let index = page(
        &layout,
        "mothrix: a Matrix client for the terminal",
        TAGLINE,
        None,
        "",
        &home,
    )?;
    files.insert("index.html".into(), index.into_bytes());
    let missing = read(root, "site/404.html")?;
    // Shown at any address that leads nowhere, however deep: its links
    // go from the site's top.
    let top = format!(r#"<base href="{}/">"#, escape(base.trim_end_matches('/')));
    let missing = page(&layout, "Not here · mothrix", TAGLINE, None, &top, &missing)?;
    files.insert("404.html".into(), missing.into_bytes());
    for doc in &docs {
        let title = format!("{} · mothrix", doc.title);
        let html = page(
            &layout,
            &title,
            &doc.summary,
            Some(doc.name),
            "",
            &doc.body(),
        )?;
        files.insert(format!("{}.html", doc.name), html.into_bytes());
    }

    for (from, to) in COPIED {
        files.insert((*to).into(), read_bytes(root, from)?);
    }
    for (from, to) in COPIED_DIRS {
        let dir = root.join(from);
        let entries = fs::read_dir(&dir).map_err(|e| format!("{from}: {e}"))?;
        for entry in entries {
            let entry = entry.map_err(|e| format!("{from}: {e}"))?;
            if entry.file_type().is_ok_and(|kind| kind.is_file()) {
                let name = entry.file_name().to_string_lossy().into_owned();
                files.insert(
                    format!("{to}/{name}"),
                    read_bytes(root, &format!("{from}/{name}"))?,
                );
            }
        }
    }
    Ok(files)
}

/// Writes the site into `out`, which has to be empty, missing, or a site
/// this program wrote (then emptied first). Says how many files it wrote.
fn write(out: &Path, files: &Files) -> Result<usize, String> {
    let shown = out.display();
    if out.join(MARK).is_file() {
        fs::remove_dir_all(out).map_err(|e| format!("{shown}: {e}"))?;
    } else if fs::read_dir(out).is_ok_and(|mut entries| entries.next().is_some()) {
        return Err(format!(
            "{shown} holds files of something else: give an empty folder"
        ));
    }
    for (path, content) in files {
        let target = out.join(path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        fs::write(&target, content).map_err(|e| format!("{}: {e}", target.display()))?;
    }
    fs::write(out.join(MARK), "").map_err(|e| format!("{shown}: {e}"))?;
    Ok(files.len())
}

fn read(root: &Path, path: &str) -> Result<String, String> {
    fs::read_to_string(root.join(path)).map_err(|e| format!("{path}: {e}"))
}

fn read_bytes(root: &Path, path: &str) -> Result<Vec<u8>, String> {
    fs::read(root.join(path)).map_err(|e| format!("{path}: {e}"))
}

/// A page: the layout with its title, description, menu (the document
/// shown marked), what else goes into its head, and its content.
fn page(
    layout: &str,
    title: &str,
    description: &str,
    current: Option<&str>,
    head: &str,
    main: &str,
) -> Result<String, String> {
    let nav: String = PAGES
        .iter()
        .map(|(name, label)| {
            let here = if current == Some(*name) {
                r#" aria-current="page""#
            } else {
                ""
            };
            format!(r#"<a href="{name}.html"{here}>{label}</a>"#)
        })
        .collect();
    let class = if current.is_some() { "doc" } else { "home" };
    fill(
        layout,
        &[
            ("title", &escape(title)),
            ("description", &escape(description)),
            ("nav", &nav),
            ("class", class),
            ("head", head),
            ("main", main),
        ],
    )
}

/// The template with each `{{key}}` replaced by its value, in one pass
/// (so that a value holding braces stays as it is). A key it does not
/// know is an error.
fn fill(template: &str, values: &[(&str, &str)]) -> Result<String, String> {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let end = after
            .find("}}")
            .ok_or("site/layout.html: a {{ without }}")?;
        let key = after[..end].trim();
        let value = values
            .iter()
            .find(|(name, _)| *name == key)
            .ok_or_else(|| format!("site/layout.html: no value for {{{{{key}}}}}"))?;
        out.push_str(value.1);
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    Ok(out)
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// One document, made HTML.
struct Doc {
    name: &'static str,
    /// Its first heading.
    title: String,
    /// The text of its first paragraph, for the page's description.
    summary: String,
    html: String,
    /// Its second- and third-level headings, for "On this page": level,
    /// id, text.
    toc: Vec<(HeadingLevel, String, String)>,
    /// The ids of all its headings.
    ids: BTreeSet<String>,
    /// The headings of pages it links to: page and id.
    fragments: Vec<(&'static str, String)>,
}

impl Doc {
    fn render(root: &Path, name: &'static str, source: &str) -> Result<Doc, String> {
        let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_GFM;
        let events: Vec<Event> = Parser::new_ext(source, options).collect();

        // The headings' texts first, so that each gets its id as it starts.
        let mut headings = Vec::new();
        let mut in_heading: Option<(HeadingLevel, String)> = None;
        for event in &events {
            match event {
                Event::Start(Tag::Heading { level, .. }) => {
                    in_heading = Some((*level, String::new()))
                }
                Event::Text(text) | Event::Code(text) => {
                    if let Some((_, heading)) = &mut in_heading {
                        heading.push_str(text);
                    }
                }
                Event::End(TagEnd::Heading(_)) => headings.extend(in_heading.take()),
                _ => {}
            }
        }
        let mut seen = BTreeMap::new();
        let headings: Vec<(HeadingLevel, String, String)> = headings
            .into_iter()
            .map(|(level, text)| (level, unique(&mut seen, slug(&text)), text))
            .collect();
        let title = headings
            .iter()
            .find(|(level, _, _)| *level == HeadingLevel::H1)
            .map(|(_, _, text)| text.clone())
            .ok_or_else(|| format!("docs/{name}.md has no # heading"))?;

        let mut summary = String::new();
        let mut summary_done = false;
        let mut in_paragraph = false;
        let mut fragments = Vec::new();
        // In a link to another page whose words are its file name: that
        // name, and the page's name in the menu, which the words become.
        let mut file_named: Option<(String, &str)> = None;
        let mut ids = headings.iter().map(|(_, id, _)| id.clone());
        let mut out = Vec::with_capacity(events.len());
        for event in events {
            let event = match event {
                Event::Start(Tag::Heading {
                    level,
                    classes,
                    attrs,
                    ..
                }) => Event::Start(Tag::Heading {
                    level,
                    id: ids.next().map(CowStr::from),
                    classes,
                    attrs,
                }),
                Event::Start(Tag::Link {
                    link_type,
                    dest_url,
                    title,
                    id,
                }) => {
                    let href = match link(root, name, &dest_url)? {
                        Target::Page { page, fragment } => {
                            if let Some(fragment) = &fragment {
                                fragments.push((page, fragment.clone()));
                            }
                            if dest_url.split('#').next() == Some(&format!("{page}.md")) {
                                let label =
                                    PAGES.iter().find(|(p, _)| *p == page).map_or(page, |p| p.1);
                                file_named = Some((format!("{page}.md"), label));
                            }
                            match fragment {
                                Some(fragment) if page == name => format!("#{fragment}"),
                                Some(fragment) => format!("{page}.html#{fragment}"),
                                None => format!("{page}.html"),
                            }
                        }
                        Target::Href(href) => href,
                    };
                    Event::Start(Tag::Link {
                        link_type,
                        dest_url: href.into(),
                        title,
                        id,
                    })
                }
                Event::End(TagEnd::Link) => {
                    file_named = None;
                    Event::End(TagEnd::Link)
                }
                Event::Text(text) | Event::Code(text)
                    if file_named.as_ref().is_some_and(|(file, _)| *file == *text) =>
                {
                    Event::Text(
                        file_named
                            .as_ref()
                            .map_or("", |(_, label)| label)
                            .to_owned()
                            .into(),
                    )
                }
                Event::Start(Tag::Image {
                    link_type,
                    dest_url,
                    title,
                    id,
                }) => {
                    let href = match link(root, name, &dest_url)? {
                        Target::Href(href) => href,
                        Target::Page { .. } => {
                            return Err(format!(
                                "docs/{name}.md shows a page as a picture: {dest_url}"
                            ));
                        }
                    };
                    Event::Start(Tag::Image {
                        link_type,
                        dest_url: href.into(),
                        title,
                        id,
                    })
                }
                event => event,
            };
            match &event {
                Event::Start(Tag::Paragraph) => in_paragraph = true,
                Event::End(TagEnd::Paragraph) => {
                    in_paragraph = false;
                    summary_done |= !summary.is_empty();
                }
                Event::Text(text) | Event::Code(text) if in_paragraph && !summary_done => {
                    summary.push_str(text)
                }
                Event::SoftBreak if in_paragraph && !summary_done => summary.push(' '),
                _ => {}
            }
            out.push(event);
        }

        let mut html = String::new();
        html::push_html(&mut html, out.into_iter());
        Ok(Doc {
            name,
            title,
            summary,
            html,
            ids: headings.iter().map(|(_, id, _)| id.clone()).collect(),
            toc: headings
                .into_iter()
                .filter(|(level, _, _)| matches!(level, HeadingLevel::H2 | HeadingLevel::H3))
                .collect(),
            fragments,
        })
    }

    /// What goes into the layout: "On this page" beside the document.
    fn body(&self) -> String {
        let mut toc = String::new();
        for (level, id, text) in &self.toc {
            let class = if *level == HeadingLevel::H3 {
                "sub"
            } else {
                "top"
            };
            toc.push_str(&format!(
                r##"<li class="{class}"><a href="#{id}">{}</a></li>"##,
                escape(text)
            ));
        }
        let toc = if toc.is_empty() {
            String::new()
        } else {
            format!(
                r#"<nav class="toc" aria-label="On this page"><p>On this page</p><ul>{toc}</ul></nav>"#
            )
        };
        format!(
            r#"<div class="doc-grid">{toc}<article class="prose">{}<p class="source"><a href="{REPO}/blob/main/docs/{}.md">This page on GitHub</a></p></article></div>"#,
            self.html, self.name
        )
    }
}

/// Where a link of a document leads.
#[derive(Debug, PartialEq)]
enum Target {
    /// Another document's page (or its own), at a heading or its top.
    Page {
        page: &'static str,
        fragment: Option<String>,
    },
    /// Anywhere else, as the page writes it.
    Href(String),
}

/// A link of `docs/{from}.md` as the site has it. A relative one that
/// leads to no file of the repository is an error.
fn link(root: &Path, from: &'static str, dest: &str) -> Result<Target, String> {
    if dest.contains("://") || dest.starts_with("mailto:") {
        return Ok(Target::Href(dest.to_owned()));
    }
    let (path, fragment) = match dest.split_once('#') {
        Some((path, fragment)) => (path, Some(fragment.to_owned())),
        None => (dest, None),
    };
    if path.is_empty() {
        return Ok(Target::Page {
            page: from,
            fragment,
        });
    }
    let broken = || format!("docs/{from}.md links to {dest}, which is not there");
    let mut parts: Vec<&str> = vec!["docs"];
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop().ok_or_else(broken)?;
            }
            part => parts.push(part),
        }
    }
    let normal = parts.join("/");
    if let Some(page) = PAGES
        .iter()
        .find(|(page, _)| normal == format!("docs/{page}.md"))
        .map(|(page, _)| *page)
    {
        return Ok(Target::Page { page, fragment });
    }
    let on_disk = root.join(&normal);
    if normal.is_empty() || !on_disk.exists() {
        return Err(broken());
    }
    let fragment = fragment.map(|f| format!("#{f}")).unwrap_or_default();
    for (dir, to) in COPIED_DIRS {
        if let Some(rest) = normal.strip_prefix(&format!("{dir}/")) {
            return Ok(Target::Href(format!("{to}/{rest}{fragment}")));
        }
    }
    let kind = if on_disk.is_dir() { "tree" } else { "blob" };
    Ok(Target::Href(format!(
        "{REPO}/{kind}/main/{normal}{fragment}"
    )))
}

/// A heading's id as GitHub makes it, so that the docs' links work on
/// both: lower case, spaces as hyphens, punctuation left out.
fn slug(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            c if c.is_alphanumeric() || c == '-' || c == '_' => Some(c),
            _ => None,
        })
        .collect()
}

/// The id, or with "-1", "-2" … where a heading before had it.
fn unique(seen: &mut BTreeMap<String, usize>, id: String) -> String {
    let count = seen.entry(id.clone()).or_insert(0);
    let unique = if *count == 0 {
        id.clone()
    } else {
        format!("{id}-{count}")
    };
    *count += 1;
    if unique != id {
        seen.entry(unique.clone()).or_insert(1);
    }
    unique
}

/// Every link to a heading of a page finds it there.
fn check_fragments(docs: &[Doc]) -> Result<(), String> {
    for doc in docs {
        for (page, fragment) in &doc.fragments {
            let target = docs
                .iter()
                .find(|d| d.name == *page)
                .expect("a page of PAGES");
            if !target.ids.contains(fragment) {
                return Err(format!(
                    "docs/{}.md links to {page}.md#{fragment}, a heading {page}.md does not have",
                    doc.name
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_get_githubs_ids() {
        assert_eq!(
            slug("Where mothrix keeps its files"),
            "where-mothrix-keeps-its-files"
        );
        assert_eq!(
            slug("The desktop GUI (Linux, Windows)"),
            "the-desktop-gui-linux-windows"
        );
        assert_eq!(slug("Noël's config.toml"), "noëls-configtoml");
        let mut seen = BTreeMap::new();
        let ids: Vec<String> = ["open", "open", "open-1", "open"]
            .into_iter()
            .map(|text| unique(&mut seen, text.to_owned()))
            .collect();
        assert_eq!(ids, ["open", "open-1", "open-1-1", "open-2"]);
    }

    #[test]
    fn links_lead_to_pages_copies_or_github() {
        let root = repo_root();
        assert_eq!(
            link(&root, "features", "usage.md#keys"),
            Ok(Target::Page {
                page: "usage",
                fragment: Some("keys".into())
            })
        );
        assert_eq!(
            link(&root, "usage", "#commands"),
            Ok(Target::Page {
                page: "usage",
                fragment: Some("commands".into())
            })
        );
        assert_eq!(
            link(&root, "desktop", "screenshots/desktop.png"),
            Ok(Target::Href("screenshots/desktop.png".into()))
        );
        assert_eq!(
            link(&root, "ios", "../AGENTS.md#open"),
            Ok(Target::Href(format!("{REPO}/blob/main/AGENTS.md#open")))
        );
        assert_eq!(
            link(&root, "configuration", "../packaging/noctalia/mothrix/"),
            Ok(Target::Href(format!(
                "{REPO}/tree/main/packaging/noctalia/mothrix"
            )))
        );
        assert_eq!(
            link(&root, "usage", "https://matrix.org"),
            Ok(Target::Href("https://matrix.org".into()))
        );
        assert!(link(&root, "usage", "nothing-here.md").is_err());
        assert!(link(&root, "usage", "../../../etc/passwd").is_err());
    }

    #[test]
    fn a_document_becomes_a_page() {
        let source = "# Using it\n\nFirst `words`\nhere.\n\n## Keys\n\nSee [usage.md](usage.md#keys), \
                      [the features](features.md) and [below](#keys).\n\n## Keys\n";
        let doc = Doc::render(&repo_root(), "usage", source).unwrap();
        assert_eq!(doc.title, "Using it");
        assert_eq!(doc.summary, "First words here.");
        assert!(
            doc.html.contains(r#"<h2 id="keys">Keys</h2>"#),
            "{}",
            doc.html
        );
        assert!(doc.html.contains(r#"<h2 id="keys-1">Keys</h2>"#));
        assert!(
            doc.html.contains(r##"<a href="#keys">Usage</a>"##),
            "{}",
            doc.html
        );
        assert!(
            doc.html
                .contains(r#"<a href="features.html">the features</a>"#)
        );
        assert!(doc.html.contains(r##"<a href="#keys">below</a>"##));
        assert_eq!(doc.toc.len(), 2);
    }

    #[test]
    fn a_link_to_a_missing_heading_fails() {
        let root = repo_root();
        let docs = vec![
            Doc::render(&root, "usage", "# Usage\n\n[x](features.md#nowhere)\n").unwrap(),
            Doc::render(&root, "features", "# Features\n\n## Somewhere\n").unwrap(),
        ];
        let error = check_fragments(&docs).unwrap_err();
        assert!(error.contains("features.md#nowhere"), "{error}");
    }

    #[test]
    fn the_layout_is_filled_once() {
        let filled = fill(
            "<t>{{ title }}</t>{{main}}",
            &[("title", "a {{main}}"), ("main", "b")],
        );
        assert_eq!(filled.unwrap(), "<t>a {{main}}</t>b");
        assert!(fill("{{nope}}", &[]).is_err());
    }

    /// The site as it is in the repository builds: every link of the docs
    /// leads somewhere.
    #[test]
    fn the_site_builds() {
        let files = build(&repo_root(), "/mothrix").unwrap();
        for name in [
            "index.html",
            "404.html",
            "style.css",
            "img/logo.png",
            "screenshots/terminal.png",
        ] {
            assert!(files.contains_key(name), "{name}");
        }
        for (page, _) in PAGES {
            assert!(files.contains_key(&format!("{page}.html")), "{page}");
        }
        let install = String::from_utf8(files["install.html"].clone()).unwrap();
        assert!(install.contains(r#"href="configuration.html#where-mothrix-keeps-its-files""#));
        assert!(install.contains(r#"<a href="install.html" aria-current="page">"#));
        assert!(!install.contains("{{"));
        assert!(!install.contains("<base"));
        let missing = String::from_utf8(files["404.html"].clone()).unwrap();
        assert!(missing.contains(r#"<base href="/mothrix/">"#));
    }
}
