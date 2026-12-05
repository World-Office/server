//! The pdf.js bridge: the ONLY browser-JS dependency of this app, kept inside it (the shell
//! stays pdf-agnostic). The React reference app imports `pdfjs-dist` the same way this
//! imports the vendored `pdfjs/pdf-glue.js` module — dynamic `import()` of the files trunk
//! copies to `dist/pdfjs/` (see `pdf-glue.js` for the JS half).
//!
//! Every function here compiles on the host (js-sys does) and answers honestly when there
//! is no browser — host tests never call them, and a failure lands on the status line, not
//! in a panic. All rendering math that can be host-tested lives in [`crate::ops`].

use js_sys::Uint8Array;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

use crate::ops::TextItem;

thread_local! {
    static GLUE: std::cell::RefCell<Option<JsValue>> = std::cell::RefCell::new(None);
}

/// `true` on non-wasm targets — pdf.js needs a browser.
fn host() -> bool {
    cfg!(not(target_arch = "wasm32"))
}

/// The `pdfjs/pdf-glue.js` module namespace, imported once per thread (document-relative,
/// so the app works at any deployment path). Kept as a raw `JsValue`: module namespace
/// objects are exotic and FAIL js-sys's `instanceof Object` probe, so `Reflect` is the
/// only honest way into their exports.
async fn glue() -> Result<JsValue, String> {
    if host() {
        return Err("pdf.js needs a browser — there is none on this target".to_string());
    }
    if let Some(g) = GLUE.with(|c| c.borrow().clone()) {
        return Ok(g);
    }
    let promise = js_sys::eval("import(new URL('pdfjs/pdf-glue.js', document.baseURI).href)")
        .map_err(|e| format!("pdf.js glue import failed: {e:?}"))?;
    let promise = promise
        .dyn_into::<js_sys::Promise>()
        .map_err(|_| "pdf.js glue import did not return a promise".to_string())?;
    let ns = JsFuture::from(promise)
        .await
        .map_err(|e| format!("pdf.js glue module failed to load: {e:?}"))?;
    if !ns.is_object() {
        return Err("pdf.js glue module did not resolve to a namespace".to_string());
    }
    GLUE.with(|c| *c.borrow_mut() = Some(ns.clone()));
    Ok(ns)
}

/// Call `glue.<fn>` with `args`; a JS exception becomes one honest sentence.
async fn call(name: &str, args: &[JsValue]) -> Result<JsValue, String> {
    let g = glue().await?;
    let f = js_sys::Reflect::get(&g, &JsValue::from_str(name))
        .map_err(|e| format!("pdf.js glue has no {name}: {e:?}"))?
        .dyn_into::<js_sys::Function>()
        .map_err(|_| format!("pdf.js glue {name} is not a function"))?;
    let promise = f
        .apply(&g, &js_sys::Array::from_iter(args.iter()))
        .map_err(|e| format!("{name} failed to start: {e:?}"))?
        .dyn_into::<js_sys::Promise>()
        .map_err(|_| format!("{name} did not return a promise"))?;
    JsFuture::from(promise)
        .await
        .map_err(|e| format!("{name}: {e:?}"))
}

/// Open PDF bytes in pdf.js; answers the page count. The glue configures the vendored
/// worker + standard fonts (all local files — the gate never touches a CDN).
pub async fn open(bytes: &[u8]) -> Result<u32, String> {
    if host() {
        return Err("pdf.js needs a browser — there is none on this target".to_string());
    }
    let n = call("open", &[JsValue::from(Uint8Array::from(bytes))]).await?;
    n.as_f64()
        .map(|v| v as u32)
        .ok_or_else(|| "open: no page count".to_string())
}

/// Render page `page1` (1-based) at `scale` (canvas px per pt) → RGBA bytes.
pub async fn render_rgba(page1: u32, scale: f64) -> Result<Vec<u8>, String> {
    if host() {
        return Err("pdf.js needs a browser — there is none on this target".to_string());
    }
    let v = call(
        "render",
        &[JsValue::from_f64(f64::from(page1)), JsValue::from_f64(scale)],
    )
    .await?;
    let arr = Uint8Array::new(&v);
    Ok(arr.to_vec())
}

/// The page's text items (pdf pt, y top-origin) for the text layer + search-hit markers.
pub async fn text_items(page1: u32, page_h_pt: f64) -> Result<Vec<TextItem>, String> {
    if host() {
        return Err("pdf.js needs a browser — there is none on this target".to_string());
    }
    let v = call(
        "text",
        &[JsValue::from_f64(f64::from(page1)), JsValue::from_f64(page_h_pt)],
    )
    .await?;
    let arr = js_sys::Array::from(&v);
    let mut out = Vec::with_capacity(arr.length() as usize);
    for item in arr.iter() {
        let get = |k: &str| js_sys::Reflect::get(&item, &JsValue::from_str(k));
        let text = get("str")
            .ok()
            .and_then(|v| v.as_string())
            .ok_or("text item without str")?;
        let num = |k: &str| get(k).ok().and_then(|v| v.as_f64()).unwrap_or(0.0);
        out.push(TextItem {
            text,
            x: num("x") as f32,
            y: num("y") as f32,
            w: num("w") as f32,
            h: num("h") as f32,
        });
    }
    Ok(out)
}
