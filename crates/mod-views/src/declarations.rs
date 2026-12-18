//! The TypeScript declarations of the module a view imports, `navi.d.ts`:
//! what an author's editor reads to know the parts and `cx`. They are
//! written by hand and checked here against `navi.js`, so that a part or a
//! method added to one and not the other fails the tests.

/// The declarations, as written. `CommandName` and `IconName` are declared
/// as strings: whoever writes them out for authors may name every one.
pub const DECLARATIONS: &str = include_str!("navi.d.ts");

#[cfg(test)]
mod tests {
    use super::DECLARATIONS;

    const MODULE: &str = include_str!("navi.js");

    /// The names of the functions the module exports.
    fn exported_functions() -> Vec<&'static str> {
        MODULE
            .lines()
            .filter_map(|line| line.strip_prefix("export function "))
            .filter_map(|rest| rest.split('(').next())
            .collect()
    }

    /// The methods of `cx`, as `notify` or `store.get`.
    fn cx_methods() -> Vec<String> {
        // A checkout on Windows may end its lines with CR LF.
        let module = MODULE.replace("\r\n", "\n");
        let start = module
            .find("function context()")
            .expect("navi.js makes cx in context()");
        let body = &module[start..];
        let end = body.find("\n}\n").expect("context() ends");
        let mut methods = Vec::new();
        let mut within: Option<&str> = None;
        for line in body[..end].lines() {
            let indent = line.len() - line.trim_start().len();
            let line = line.trim();
            let name = line.split(['(', ':']).next().unwrap_or_default();
            let is_name = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric());
            match indent {
                4 if line.contains(": Object.freeze(") && is_name => within = Some(name),
                4 if line.ends_with(") {") && is_name => {
                    within = None;
                    methods.push(name.to_string());
                }
                6 if line.ends_with(") {") && is_name => {
                    if let Some(outer) = within {
                        methods.push(format!("{outer}.{name}"));
                    }
                }
                _ => {}
            }
        }
        methods
    }

    #[test]
    fn every_part_navi_exports_is_declared() {
        let parts = exported_functions();
        assert!(
            parts.contains(&"stack") && parts.contains(&"empty"),
            "{parts:?}"
        );
        for part in parts {
            assert!(
                DECLARATIONS.contains(&format!("export function {part}(")),
                "navi.d.ts does not declare {part}"
            );
        }
        assert!(MODULE.contains("export class View"));
        assert!(DECLARATIONS.contains("export class View"));
    }

    #[test]
    fn every_method_of_cx_is_declared() {
        let methods = cx_methods();
        assert!(
            methods.contains(&"notify".to_string()) && methods.contains(&"timer.every".to_string()),
            "{methods:?}"
        );
        let cx = &DECLARATIONS[DECLARATIONS
            .find("export interface Cx")
            .expect("Cx is declared")..];
        for method in methods {
            let name = method.rsplit('.').next().unwrap_or(&method);
            assert!(
                cx.contains(&format!("{name}(")),
                "navi.d.ts does not declare cx.{method}"
            );
        }
    }

    #[test]
    fn the_names_to_fill_in_are_declared_as_strings() {
        assert!(DECLARATIONS.contains("export type CommandName = string;"));
        assert!(DECLARATIONS.contains("export type IconName = string;"));
    }
}
