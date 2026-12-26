use grammar_wasm_support::ast_to_json_string;
use language_parser::try_create_css_parser;
use wasm_bindgen::prelude::*;

fn to_js_error(message: impl Into<String>) -> JsValue {
    JsValue::from_str(&message.into())
}

#[wasm_bindgen]
pub fn parse(source: &str) -> Result<String, JsValue> {
    let mut parser = try_create_css_parser(source)
        .map_err(|e| to_js_error(format!("CSS tokenization failed: {e}")))?;
    let ast = parser
        .parse()
        .map_err(|e| to_js_error(format!("CSS parse failed: {e}")))?;
    ast_to_json_string(ast).map_err(|e| JsValue::from_str(&e.to_string()))
}

#[cfg(not(target_arch = "wasm32"))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapper_parses_to_json() {
        let json = parse("body { color: red; }").unwrap();
        assert!(json.contains("\"rule_name\""));
    }
}
