use std::{borrow::Cow, rc::Rc};

use futures::{StreamExt as _, channel::oneshot};
use gpui_kit::App;
use wasm_bindgen::{JsCast as _, prelude::*};
use web_sys::{BinaryType, MessageEvent, WebSocket};

#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
    let _ = console_log::init_with_level(log::Level::Info);
    wasm_bindgen_futures::spawn_local(async {
        if let Err(e) = run().await {
            log::error!("Nucleus を始められなかった: {e}");
            show_error(&e);
        }
    });
}

async fn run() -> Result<(), String> {
    let (client, challenge) = connect(&ws_url()?).await?;
    // 入る手続き: このブラウザの鍵で合図に署名する。持ち主の承認が要るサーバーでは、許されるまで待つ。
    let me = browser_identity()?;
    show_status(&format!(
        "{} として入ろうとしています… / Joining as {}（{}）",
        me.name,
        me.name,
        me.uuid()
    ));
    client
        .join(me.name.clone(), me.public().to_vec(), me.sign(&challenge))
        .await
        .map_err(|e| format!("入れませんでした: {e}"))?;
    let info = client.bootstrap().await.map_err(|e| e.to_string())?;
    // 日本語などのフォント（サーバーにあれば）。なくても動く。
    let cjk = fetch_bytes("/fonts/cjk.otf").await.ok();
    let language = web_sys::window()
        .map(|w| w.navigator().language().unwrap_or_default())
        .unwrap_or_default();

    if let Some(loc) = web_sys::window().map(|w| w.location()) {
        let _ = workspace::ASSET_ORIGIN.set(loc.origin().unwrap_or_default());
    }
    // `?webgl` で WebGL を使う（WebGPU のないブラウザや、試験用のブラウザ）。
    let href = web_sys::window()
        .and_then(|w| w.location().href().ok())
        .unwrap_or_default();
    // WebGPU のないブラウザでは、自動で WebGL にする。
    let has_webgpu = web_sys::window()
        .map(|w| js_sys::Reflect::has(&w.navigator(), &"gpu".into()).unwrap_or(false))
        .unwrap_or(false);
    let backend = if href.contains("webgl") || !has_webgpu {
        gpui_kit::web::WebBackendPreference::WebGl
    } else {
        gpui_kit::web::WebBackendPreference::Auto
    };
    let platform = Rc::new(gpui_kit::web::WebPlatform::new_with_backend(false, backend));
    gpui_kit::Application::with_platform(platform)
        .with_assets(workspace::Assets)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            let mut fonts = workspace::fonts();
            // gpui の既定の UI フォント（.SystemUIFont）の代わり。
            fonts.push(Cow::Borrowed(
                include_bytes!("../../../assets/fonts/IBMPlexSans-Regular.ttf").as_slice(),
            ));
            if let Some(cjk) = cjk {
                fonts.push(Cow::Owned(cjk));
            }
            if let Err(e) = cx.text_system().add_fonts(fonts) {
                log::error!("フォントを読み込めなかった: {e}");
            }
            theme::init(theme::Mode::Dark, cx);
            let lang = language.parse().unwrap_or_else(|_| i18n::detect_language());
            i18n::init(lang, cx);
            remote::set_global(client, info, cx);
            workspace::init(cx);
            for e in workspace::init_settings(cx) {
                log::error!("設定を反映できなかった: {e}");
            }
            workspace::start_extensions(cx);
            if let Err(e) = workspace::open_main_window(Vec::new(), cx) {
                log::error!("ウィンドウを開けなかった: {e}");
            }
            // 画面ができたので、読み込み中の表示を消す。
            if let Some(el) = web_sys::window()
                .and_then(|w| w.document())
                .and_then(|d| d.get_element_by_id("nucleus-loading"))
            {
                el.remove();
            }
        });
    Ok(())
}

/// ページと同じサーバーの `/ws`（https なら wss）。
fn ws_url() -> Result<String, String> {
    let loc = web_sys::window().ok_or("window がない")?.location();
    let proto = loc.protocol().map_err(|_| "protocol")?;
    let host = loc.host().map_err(|_| "host")?;
    let scheme = if proto == "https:" { "wss" } else { "ws" };
    Ok(format!("{scheme}://{host}/ws"))
}

/// このブラウザの ID（localStorage に置く。なければ作る）。
fn browser_identity() -> Result<identity::Identity, String> {
    const KEY: &str = "nucleus.identity";
    let window = web_sys::window().ok_or("window がない")?;
    let storage = window.local_storage().ok().flatten();
    if let Some(saved) = storage
        .as_ref()
        .and_then(|s| s.get_item(KEY).ok().flatten())
        .and_then(|t| identity::Identity::from_json(&t))
    {
        return Ok(saved);
    }
    let mut seed = [0u8; 32];
    window
        .crypto()
        .map_err(|_| "crypto がない")?
        .get_random_values_with_u8_array(&mut seed)
        .map_err(|_| "乱数を作れない")?;
    let tag: String = seed[..2].iter().map(|b| format!("{b:02x}")).collect();
    let me = identity::Identity::new(format!("Guest-{tag}"), seed);
    if let Some(s) = storage {
        let _ = s.set_item(KEY, &me.to_json());
    }
    Ok(me)
}

/// WebSocket でつなぐ。フレームはバイナリで、remote の取り決めのまま送り合う。
/// 返り値は窓口と、サーバーが最初に送ってくる合図（入る手続きで署名するもの）。
async fn connect(url: &str) -> Result<(remote::Client, Vec<u8>), String> {
    let ws = WebSocket::new(url).map_err(|e| format!("{e:?}"))?;
    ws.set_binary_type(BinaryType::Arraybuffer);
    let (out_tx, mut out_rx) = futures::channel::mpsc::unbounded::<Vec<u8>>();
    let client = remote::Client::new(Box::new(move |bytes| {
        let _ = out_tx.unbounded_send(bytes);
    }));

    // サーバーが最初に送ってくる合図を受け取る。
    let mut challenge = client.subscribe_where(|e| matches!(e, remote::Event::JoinChallenge(_)));
    let c = client.clone();
    let on_message = Closure::<dyn FnMut(MessageEvent)>::new(move |e: MessageEvent| {
        if let Ok(buf) = e.data().dyn_into::<js_sys::ArrayBuffer>() {
            c.receive(&js_sys::Uint8Array::new(&buf).to_vec());
        }
    });
    ws.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
    on_message.forget();

    let c = client.clone();
    let on_close = Closure::<dyn FnMut()>::new(move || {
        c.disconnected();
        show_error("サーバーとのつながりが切れました。ページを読み込み直してください。");
    });
    ws.set_onclose(Some(on_close.as_ref().unchecked_ref()));
    on_close.forget();

    let (open_tx, open_rx) = oneshot::channel::<Result<(), String>>();
    let open_tx = Rc::new(std::cell::RefCell::new(Some(open_tx)));
    let t = open_tx.clone();
    let on_open = Closure::<dyn FnMut()>::new(move || {
        if let Some(tx) = t.borrow_mut().take() {
            let _ = tx.send(Ok(()));
        }
    });
    ws.set_onopen(Some(on_open.as_ref().unchecked_ref()));
    on_open.forget();
    let t = open_tx.clone();
    let on_error = Closure::<dyn FnMut()>::new(move || {
        if let Some(tx) = t.borrow_mut().take() {
            let _ = tx.send(Err("サーバーにつなげなかった（ログインし直してください）".into()));
        }
    });
    ws.set_onerror(Some(on_error.as_ref().unchecked_ref()));
    on_error.forget();
    open_rx.await.map_err(|_| "つなげなかった".to_string())??;

    // 送るものは、届いた順に WebSocket へ。
    wasm_bindgen_futures::spawn_local(async move {
        while let Some(bytes) = out_rx.next().await {
            if ws.send_with_u8_array(&bytes).is_err() {
                break;
            }
        }
    });
    let challenge = match challenge.next().await {
        Some(remote::Event::JoinChallenge(c)) => c,
        _ => return Err("サーバーから合図が来なかった".into()),
    };
    Ok((client, challenge))
}

/// 読み込み中の表示を書き換える（入る手続きの間など）。
fn show_status(message: &str) {
    if let Some(el) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id("nucleus-loading"))
    {
        el.set_text_content(Some(message));
    }
}

async fn fetch_bytes(path: &str) -> Result<Vec<u8>, String> {
    let window = web_sys::window().ok_or("window がない")?;
    let resp = wasm_bindgen_futures::JsFuture::from(window.fetch_with_str(path))
        .await
        .map_err(|e| format!("{e:?}"))?;
    let resp: web_sys::Response = resp.dyn_into().map_err(|_| "response")?;
    if !resp.ok() {
        return Err(format!("{path}: {}", resp.status()));
    }
    let buf = wasm_bindgen_futures::JsFuture::from(resp.array_buffer().map_err(|e| format!("{e:?}"))?)
        .await
        .map_err(|e| format!("{e:?}"))?;
    Ok(js_sys::Uint8Array::new(&buf).to_vec())
}

/// 画面の上に、問題を文字で出す（gpui が動く前でも見えるように、HTML で）。
fn show_error(message: &str) {
    if let Some(el) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id("nucleus-error"))
    {
        el.set_text_content(Some(message));
        let _ = el.set_attribute("style", "display:block");
    }
}
