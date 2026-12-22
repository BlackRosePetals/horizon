//! The API's own functions that make a host call inside (`ToServer::send` makes
//! `Host::check_payload_token`). A mod's `uses.json` names what its source writes, so it lists the
//! wrapper and not the call: with this table the game still refuses the mod at load when that call
//! changed, instead of stopping it in the middle of a world.
//!
//! The source is read by name, without types. A method called by a name that several of the API's
//! types have counts only where the caller mentions the type.

use super::Method;
use proc_macro2::{Delimiter, TokenStream, TokenTree};
use quote::ToTokens;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use syn::{ImplItem, Item, TraitItem};

/// How a body names what it calls.
#[derive(Debug, PartialEq, Eq)]
enum Callee {
    /// `name(…)` or `module::name(…)`.
    Free(String),
    /// `Type::name`, called or passed on.
    Of(String, String),
    /// `receiver.name(…)`; true for `self`.
    Method(String, bool),
}

struct Function {
    /// How a uses table names it: `Owner::name`, `fn:name`, `type:Name` for what an `impl Trait
    /// for Name` runs, `macro:name`.
    items: Vec<String>,
    /// The type or trait it is a method of, empty for none.
    owner: String,
    name: String,
    callees: Vec<Callee>,
    mentions: BTreeSet<String>,
}

fn is_type(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_uppercase())
}

fn idents(tokens: TokenStream, out: &mut BTreeSet<String>) {
    for token in tokens {
        match token {
            TokenTree::Ident(ident) => {
                out.insert(ident.to_string());
            }
            TokenTree::Group(group) => idents(group.stream(), out),
            _ => {}
        }
    }
}

fn callees(tokens: TokenStream, out: &mut Vec<Callee>) {
    let tokens: Vec<_> = tokens.into_iter().collect();
    let punct = |at: Option<usize>, wanted: char| {
        at.and_then(|at| tokens.get(at))
            .is_some_and(|token| matches!(token, TokenTree::Punct(p) if p.as_char() == wanted))
    };
    let ident = |at: Option<usize>| match at.and_then(|at| tokens.get(at)) {
        Some(TokenTree::Ident(ident)) => Some(ident.to_string()),
        _ => None,
    };
    for (at, token) in tokens.iter().enumerate() {
        match token {
            TokenTree::Group(group) => callees(group.stream(), out),
            TokenTree::Ident(name) => {
                let name = name.to_string();
                // Past a turbofish.
                let mut next = at + 1;
                if punct(Some(next), ':')
                    && punct(Some(next + 1), ':')
                    && punct(Some(next + 2), '<')
                {
                    let mut depth = 0;
                    next += 2;
                    while next < tokens.len() {
                        depth += i32::from(punct(Some(next), '<'));
                        depth -=
                            i32::from(punct(Some(next), '>') && !punct(next.checked_sub(1), '-'));
                        next += 1;
                        if depth == 0 {
                            break;
                        }
                    }
                }
                let called = matches!(tokens.get(next), Some(TokenTree::Group(group))
                    if group.delimiter() == Delimiter::Parenthesis);
                let before = at.checked_sub(1);
                if punct(before, ':') && punct(at.checked_sub(2), ':') {
                    match ident(at.checked_sub(3)) {
                        Some(owner) if is_type(&owner) => out.push(Callee::Of(owner, name)),
                        _ if called => out.push(Callee::Free(name)),
                        _ => {}
                    }
                } else if punct(before, '.') {
                    if called {
                        let own = ident(at.checked_sub(2)).as_deref() == Some("self")
                            && !punct(at.checked_sub(3), '.');
                        out.push(Callee::Method(name, own));
                    }
                } else if called && ident(before).as_deref() != Some("fn") {
                    out.push(Callee::Free(name));
                }
            }
            _ => {}
        }
    }
}

#[derive(Default)]
struct Source {
    functions: Vec<Function>,
    /// What each type's definition names.
    fields: BTreeMap<String, BTreeSet<String>>,
}

impl Source {
    fn function(&mut self, items: Vec<String>, owner: &str, name: String, code: &dyn ToTokens) {
        let tokens = code.to_token_stream();
        let (mut found, mut mentions) = (Vec::new(), BTreeSet::new());
        callees(tokens.clone(), &mut found);
        idents(tokens, &mut mentions);
        mentions.insert(owner.to_owned());
        self.functions.push(Function {
            items,
            owner: owner.to_owned(),
            name,
            callees: found,
            mentions,
        });
    }

    fn read(&mut self, items: &[Item]) {
        for item in items {
            match item {
                Item::Fn(function) => {
                    let name = crate::source::unraw(&function.sig.ident);
                    self.function(vec![format!("fn:{name}")], "", name, function);
                }
                Item::Impl(block) => {
                    let syn::Type::Path(ty) = &*block.self_ty else {
                        continue;
                    };
                    let Some(owner) = ty.path.segments.last() else {
                        continue;
                    };
                    let owner = owner.ident.to_string();
                    let of = (block.trait_.as_ref())
                        .and_then(|(_, path, _)| path.segments.last())
                        .map(|segment| segment.ident.to_string());
                    for item in &block.items {
                        let ImplItem::Fn(function) = item else {
                            continue;
                        };
                        let name = crate::source::unraw(&function.sig.ident);
                        let mut items = vec![format!("{owner}::{name}")];
                        if let Some(of) = &of {
                            items.push(format!("type:{owner}"));
                            items.push(format!("{of}::{name}"));
                        }
                        self.function(items, &owner, name, function);
                    }
                }
                Item::Trait(of) => {
                    let owner = of.ident.to_string();
                    for item in &of.items {
                        if let TraitItem::Fn(function) = item
                            && function.default.is_some()
                        {
                            let name = crate::source::unraw(&function.sig.ident);
                            let items = vec![format!("{owner}::{name}")];
                            self.function(items, &owner, name, function);
                        }
                    }
                }
                Item::Macro(of) => {
                    if let Some(name) = &of.ident {
                        let name = name.to_string();
                        self.function(vec![format!("macro:{name}")], "", String::new(), of);
                    }
                }
                Item::Struct(of) => idents(
                    of.fields.to_token_stream(),
                    self.fields.entry(of.ident.to_string()).or_default(),
                ),
                Item::Mod(of) if !mod_source::modules::test_only(&of.attrs) => {
                    if let Some((_, items)) = &of.content {
                        self.read(items);
                    }
                }
                _ => {}
            }
        }
    }
}

/// Which of `calls` (host calls as `Owner::name`) each function in `source` makes, itself or
/// through others.
fn reached(source: Source, calls: &BTreeSet<String>) -> BTreeMap<String, BTreeSet<String>> {
    let Source {
        mut functions,
        fields,
    } = source;
    let mut hosts: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for call in calls {
        let (owner, name) = call.split_once("::").expect("a call has an owner");
        hosts.entry(name).or_default().push(owner);
    }
    let answers = |host: &str, owner: &str| host.ends_with(owner) || owner.ends_with(host);
    // In a mod these are the import itself; a default body never runs.
    functions.retain(|function| {
        function.owner.is_empty()
            || !(hosts.get(function.name.as_str()))
                .is_some_and(|hosts| hosts.iter().any(|host| answers(host, &function.owner)))
    });
    let mut named: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (at, function) in functions.iter().enumerate() {
        named.entry(function.name.as_str()).or_default().push(at);
    }
    let mut makes: Vec<BTreeSet<String>> = Vec::with_capacity(functions.len());
    let mut leads: Vec<BTreeSet<usize>> = Vec::with_capacity(functions.len());
    for function in &functions {
        let of_fields = fields.get(&function.owner);
        let mentions = |owner: &str| {
            let is = |name: &String| match owner.contains("Backend") {
                true => name.to_ascii_lowercase().contains("backend"),
                false => name.ends_with(owner),
            };
            function.mentions.iter().any(is) || of_fields.is_some_and(|names| names.iter().any(is))
        };
        let (mut made, mut led) = (BTreeSet::new(), BTreeSet::new());
        for callee in &function.callees {
            let (name, of, own) = match callee {
                Callee::Free(name) => {
                    let free = |at: &&usize| functions[**at].owner.is_empty();
                    led.extend(named.get(name.as_str()).into_iter().flatten().filter(free));
                    continue;
                }
                Callee::Of(owner, name) if owner == "Self" => (name, Some(&function.owner), false),
                Callee::Of(owner, name) => (name, Some(owner), false),
                Callee::Method(name, own) => (name, None, *own),
            };
            let hosts = hosts.get(name.as_str()).map_or(&[][..], Vec::as_slice);
            let methods: Vec<usize> = (named.get(name.as_str()).into_iter().flatten())
                .copied()
                .filter(|at| !functions[*at].owner.is_empty())
                .collect();
            let owners: BTreeSet<&str> = (hosts.iter().copied())
                .chain(methods.iter().map(|at| functions[*at].owner.as_str()))
                .collect();
            let is = |owner: &str| match of {
                Some(of) => owner == of,
                None => own && owner == function.owner || mentions(owner),
            };
            // A longer name that only one host trait has is that call. One that a type of the API
            // has may be a method of the standard library as well (`set_len`).
            let only = owners.len() == 1 && name.contains('_');
            made.extend(
                (hosts.iter().filter(|host| only || is(host)))
                    .map(|host| format!("{host}::{name}")),
            );
            led.extend(methods.into_iter().filter(|at| is(&functions[*at].owner)));
        }
        makes.push(made);
        leads.push(led);
    }
    loop {
        let mut grew = false;
        for at in 0..functions.len() {
            let more: Vec<String> = (leads[at].iter())
                .flat_map(|to| &makes[*to])
                .filter(|call| !makes[at].contains(*call))
                .cloned()
                .collect();
            grew |= !more.is_empty();
            makes[at].extend(more);
        }
        if !grew {
            break;
        }
    }
    let mut table: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (function, makes) in functions.iter().zip(&makes) {
        for item in function.items.iter().filter(|_| !makes.is_empty()) {
            (table.entry(item.clone()).or_default()).extend(makes.iter().cloned());
        }
    }
    table
}

/// The table for the API at `root`, whose calls are `methods`.
pub(super) fn read(
    root: &Path,
    methods: &[Method],
) -> Result<BTreeMap<String, BTreeSet<String>>, String> {
    let calls = (super::calls::imports(methods).into_iter())
        .chain(super::calls::held_methods(methods))
        .map(|m| super::names::key(m, false))
        .collect();
    let mut source = Source::default();
    // Generated lists declare most of the API's modules, so the folders are read, not the `mod`s.
    let mut folders: Vec<_> = ["horizon-mod-vocab", "horizon-mod-api"]
        .map(|krate| root.join("crates").join(krate).join("src"))
        .into();
    while let Some(folder) = folders.pop() {
        let entries = std::fs::read_dir(&folder);
        for entry in entries.map_err(|e| format!("{}: {e}", folder.display()))? {
            let path = entry.map_err(|e| e.to_string())?.path();
            let stem = path.file_stem().unwrap_or_default().to_string_lossy();
            if stem == "tests" || stem.ends_with("_tests") {
                continue;
            }
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let failed = |error: String| format!("{}: {error}", path.display());
                let text = std::fs::read_to_string(&path).map_err(|e| failed(e.to_string()))?;
                let file = syn::parse_file(&text).map_err(|e| failed(e.to_string()))?;
                source.read(&file.items);
            }
        }
    }
    let mut table = reached(source, &calls);
    // A mod that names one of the calls makes or answers it itself.
    for method in methods {
        table.remove(&super::names::key(method, false));
    }
    Ok(table)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_function_reaches_the_host_calls_its_body_makes_through_any_other() {
        let file: syn::File = syn::parse_quote! {
            pub struct Sender { host: Host }
            impl Sender {
                pub fn send(&self) { self.checked(); }
                fn checked(&self) { self.host.check(1); }
                pub fn count(&self) -> usize { self.list.take_all().len() }
            }
            impl Drop for Sender { fn drop(&mut self) { backend(|b| b.close_all::<Vec<u8>>()); } }
            pub struct Plain;
            impl Plain { pub fn check(&self) {} pub fn send(&self) { self.check(); } }
            pub fn quick(sender: &Sender) { map(Sender::send) }
            fn unrelated(other: &Other) { other.check(); }
            pub trait Host { fn check(&self) { self.log_line(); } }
            macro_rules! send { ($to:expr) => { quick($to) }; }
        };
        let mut source = Source::default();
        source.read(&file.items);
        let calls = ["Host::check", "Backend::close_all", "Host::log_line"];
        let table = reached(source, &calls.map(str::to_owned).into());
        let table: Vec<_> = (table.iter())
            .map(|(item, calls)| (item.as_str(), calls.iter().map(String::as_str).collect()))
            .collect::<Vec<(_, Vec<_>)>>();
        assert_eq!(
            table,
            [
                ("Drop::drop", vec!["Backend::close_all"]),
                ("Sender::checked", vec!["Host::check"]),
                ("Sender::drop", vec!["Backend::close_all"]),
                ("Sender::send", vec!["Host::check"]),
                ("fn:quick", vec!["Host::check"]),
                ("macro:send", vec!["Host::check"]),
                ("type:Sender", vec!["Backend::close_all"]),
            ]
        );
    }
}
