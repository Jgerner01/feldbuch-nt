// Zweck:    Plattform-Schicht für Android: Start der App (NativeActivity), Ablageorte, Ränder von Statusleiste,
//           Navigationstasten und Bildschirmtastatur, Modulfenster im Vollbild, Töne, Passwortablage,
//           Öffnen von Dateien und Bluetooth-Einstellungen. Zugriff auf die Android-API über JNI (ohne Java-Code).
// Hardware: Android-Gerät ab Android 6 (Tablet oder Telefon)
// Autor:    Johann Gerner

mod bluetooth;
mod dateiwahl;
mod usb;

pub use dateiwahl::{Dateidialog, dateiwahl_fertig};

use super::{PortListe, PortParameter, SeriellerPort, Ton};
use android_activity::AndroidApp;
use eframe::egui;
use jni::objects::{GlobalRef, JObject, JObjectArray, JString, JValue};
use jni::{JNIEnv, JavaVM};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

static APP: OnceLock<AndroidApp> = OnceLock::new();

/// Kennung der Protokollzeilen (adb logcat -s feldbuch).
const LOG_KENNUNG: &str = "feldbuch";
/// Kennungen der Geräte in den Einstellungen.
pub const USB_PRAEFIX: &str = "usb:";
pub const BT_PRAEFIX: &str = "bt:";
/// Unterordner des für den PC sichtbaren App-Speichers mit den Projekten.
const PROJEKT_ORDNER: &str = "Projekte";
/// Ein unterer Rand über diesem Anteil der Höhe ist die Bildschirmtastatur.
const TASTATUR_ANTEIL: f32 = 0.2;
/// Abstand des Eingabefelds über der Bildschirmtastatur [Punkte].
const TASTATUR_ABSTAND: f32 = 12.0;
/// Höhe der Kopfzeile der Modulfenster [Punkte].
const KOPF_HOEHE: f32 = 44.0;

// ── Start ─────────────────────────────────────────────────────────────────────

/// Einstieg aus `android_main` der App Feldbuch-Android.
pub fn starte(app: AndroidApp) {
    android_logger::init_once(android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag(LOG_KENNUNG));
    std::panic::set_hook(Box::new(|info| log::error!("Absturz: {info}")));
    richte_pfade_ein(&app);
    let _ = APP.set(app.clone());
    let options = eframe::NativeOptions { android_app: Some(app), ..Default::default() };
    let ergebnis = eframe::run_native(
        crate::WINDOW_TITLE,
        options,
        Box::new(|cc| Ok(Box::new(Huelle { app: crate::starte_app(&cc.egui_ctx), nav_unten: 0.0, verschoben: None }))),
    );
    if let Err(e) = ergebnis {
        log::error!("Oberfläche: {e}");
    }
}

/// Leitet die Ablageorte in den App-Speicher um: Einstellungen privat, Projekte und Ausgaben für den PC sichtbar.
fn richte_pfade_ein(app: &AndroidApp) {
    let intern = app.internal_data_path().unwrap_or_else(|| PathBuf::from("/data/local/tmp/feldbuch"));
    // Android/data/<Paket>/files: per USB vom PC aus erreichbar
    let extern_ = app.external_data_path().unwrap_or_else(|| intern.clone());
    let _ = std::fs::create_dir_all(extern_.join(PROJEKT_ORDNER));
    // SAFETY: wird zu Beginn von android_main aufgerufen, bevor weitere Threads starten und Umgebungsvariablen lesen.
    unsafe {
        std::env::set_var("LOCALAPPDATA", &intern);
        std::env::set_var("APPDATA", &intern);
        std::env::set_var("USERPROFILE", &extern_);
        std::env::set_var("HOME", &intern);
        std::env::set_var("TMPDIR", intern.join("tmp"));
    }
    let _ = std::fs::create_dir_all(intern.join("tmp"));
    log::info!("Daten: {}, Projekte: {}", intern.display(), extern_.display());
}

/// Ordner der Projekte im für den PC sichtbaren App-Speicher.
pub fn projekt_basis() -> PathBuf {
    APP.get()
        .and_then(|a| a.external_data_path())
        .map_or_else(|| PathBuf::from("/sdcard/Documents/Feldbuch"), |p| p.join(PROJEKT_ORDNER))
}

/// Wurzelordner der Dateiauswahl: App-Speicher, dazu „Download“, falls lesbar.
pub(crate) fn speicher_wurzeln() -> Vec<(String, PathBuf)> {
    let mut wurzeln = Vec::new();
    if let Some(p) = APP.get().and_then(|a| a.external_data_path()) {
        wurzeln.push(("Feldbuch-Daten".to_string(), p));
    }
    let download = PathBuf::from("/sdcard/Download");
    if std::fs::read_dir(&download).is_ok() {
        wurzeln.push(("Download".to_string(), download));
    }
    wurzeln
}

// ── Oberfläche ────────────────────────────────────────────────────────────────

/// Hält die Oberfläche aus Statusleiste, Navigationstasten und Bildschirmtastatur heraus.
struct Huelle {
    app: crate::gui::FeldbuchApp,
    /// Unterer Rand ohne Tastatur (Navigationstasten)
    nav_unten: f32,
    /// Ebene eines Modulfensters, die für die Tastatur nach oben geschoben wurde
    verschoben: Option<egui::LayerId>,
}

/// Freie Fläche des Bildschirms (ohne Systemleisten) des letzten Bildes, für Vollbildfenster.
static FREIE_FLAECHE: Mutex<Option<egui::Rect>> = Mutex::new(None);
/// Modulfenster des letzten Bildes mit ihren Ebenen (für die Zurück-Taste).
static MODULFENSTER: Mutex<Vec<(egui::ViewportId, egui::LayerId)>> = Mutex::new(Vec::new());
/// Modulfenster, das die Zurück-Taste schließen soll.
static ZURUECK_SCHLIESST: Mutex<Option<egui::ViewportId>> = Mutex::new(None);

/// Zurück-Taste von Android: bricht die Dateiauswahl ab, schließt sonst Dialog oder Menü (wie Esc), sonst das
/// oberste Modulfenster; im Hauptmenü kommt die App in den Hintergrund. Liefert ein Ersatzereignis (Esc).
fn zurueck_taste(ctx: &egui::Context) -> Option<egui::Event> {
    if dateiwahl::abbrechen() {
        return None;
    }
    let esc = Some(egui::Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    });
    if ctx.memory(|m| m.top_modal_layer().is_some()) || egui::Popup::is_any_open(ctx) {
        return esc;
    }
    let fenster = MODULFENSTER.lock().unwrap_or_else(|e| e.into_inner()).clone();
    // Oberste Fensterebene: ein Modulfenster wird geschlossen, ein Dialog darüber bekommt Esc
    let oben = ctx.memory(|m| m.areas().top_layer_id(egui::Order::Middle));
    if let Some((id, _)) = fenster.iter().find(|(_, ebene)| Some(*ebene) == oben) {
        *ZURUECK_SCHLIESST.lock().unwrap_or_else(|e| e.into_inner()) = Some(*id);
        return None;
    }
    if oben.is_some() {
        return esc;
    }
    // Hauptmenü: wie bei anderen Apps in den Hintergrund
    if let Err(e) = java(|env, act| env.call_method(act, "moveTaskToBack", "(Z)Z", &[JValue::Bool(1)]).map(|_| ())) {
        log::warn!("Zurück: {e:#}");
    }
    None
}

impl eframe::App for Huelle {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let ppp = ctx.pixels_per_point();
        let [l, o, r, u] = system_raender().map(|v| v / ppp);
        let flaeche = ui.max_rect();
        // Ein großer unterer Rand ist die Bildschirmtastatur. Die Oberfläche wird dafür nicht verkleinert (das
        // Eingabefeld fiele sonst im Querformat aus dem Layout, verlöre den Fokus und die Tastatur flackerte),
        // sondern wie bei „adjustPan“ nach oben geschoben.
        let tastatur = u > flaeche.height() * TASTATUR_ANTEIL;
        if !tastatur {
            self.nav_unten = u;
        }
        if let Some(ebene) = self.verschoben.take() {
            ctx.set_transform_layer(ebene, egui::emath::TSTransform::IDENTITY);
        }
        let innen = egui::Rect::from_min_max(flaeche.min + egui::vec2(l, o), flaeche.max - egui::vec2(r, self.nav_unten));
        *FREIE_FLAECHE.lock().unwrap_or_else(|e| e.into_inner()) = Some(innen);
        MODULFENSTER.lock().unwrap_or_else(|e| e.into_inner()).clear();
        let mut schub = 0.0;
        if tastatur
            && let Some(id) = ctx.memory(|m| m.focused())
            && let Some(feld) = ctx.read_response(id)
        {
            let tastatur_oben = flaeche.max.y - u;
            let noetig = feld.rect.max.y + TASTATUR_ABSTAND - tastatur_oben;
            schub = noetig.min(feld.rect.min.y - innen.min.y).max(0.0);
            // Das Feld kann in einem Modulfenster liegen: dessen Ebene mitschieben
            ctx.set_transform_layer(feld.layer_id, egui::emath::TSTransform::from_translation(egui::vec2(0.0, -schub)));
            self.verschoben = Some(feld.layer_id);
        }
        let verschiebung = egui::emath::TSTransform::from_translation(egui::vec2(0.0, -schub));
        ctx.set_transform_layer(ui.layer_id(), verschiebung);
        ui.scope_builder(egui::UiBuilder::new().max_rect(innen), |ui| eframe::App::ui(&mut self.app, ui, frame));
        dateiwahl::zeige(&ctx, innen);
        if schub > 0.0 && o > 0.0 {
            // nach oben geschobene Oberfläche nicht unter der Statusleiste zeigen
            let leiste = egui::Rect::from_min_max(flaeche.min, egui::pos2(flaeche.max.x, flaeche.min.y + o));
            ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("statusleiste")))
                .rect_filled(leiste, 0.0, egui::Color32::BLACK);
        }
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, eingabe: &mut egui::RawInput) {
        dateiwahl::wiederhole_klick(ctx, eingabe);
        let zurueck = |e: &egui::Event| matches!(e, egui::Event::Key { key: egui::Key::BrowserBack, .. });
        let gedrueckt = eingabe.events.iter().any(|e| matches!(e, egui::Event::Key { key: egui::Key::BrowserBack, pressed: true, .. }));
        if eingabe.events.iter().any(zurueck) {
            eingabe.events.retain(|e| !zurueck(e));
        }
        if gedrueckt && let Some(ersatz) = zurueck_taste(ctx) {
            // Drücken und Loslassen, damit die Taste nicht als gehalten gilt
            let mut los = ersatz.clone();
            if let egui::Event::Key { pressed, .. } = &mut los {
                *pressed = false;
            }
            eingabe.events.extend([ersatz, los]);
        }
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        eframe::App::on_exit(&mut self.app, gl);
    }
}

/// Von Statusleiste, Navigationstasten und Tastatur belegte Ränder in Pixeln (links, oben, rechts, unten).
fn system_raender() -> [f32; 4] {
    let Some(app) = APP.get() else { return [0.0; 4] };
    let Some(fenster) = app.native_window() else { return [0.0; 4] };
    let r = app.content_rect();
    let (b, h) = (fenster.width(), fenster.height());
    if r.right <= r.left || r.bottom <= r.top {
        return [0.0; 4];
    }
    [r.left, r.top, b - r.right, h - r.bottom].map(|v| v.max(0) as f32)
}

/// Mehrere Fenster gibt es unter Android nicht: eingebettete Fenster bekommen Symbole und Ersatzschriften.
pub fn richte_oberflaeche_ein(ctx: &egui::Context) {
    ctx.set_embed_viewports(true);
    use egui::epaint::text::{FontData, FontInsert, FontPriority, InsertFontFamily};
    // Symbole wie „●“, die egui selbst nicht hat, aus den Systemschriften
    for pfad in ["/system/fonts/NotoSansSymbols-Regular-Subsetted.ttf", "/system/fonts/NotoSansSymbols-Regular-Subsetted2.ttf"] {
        let Ok(bytes) = std::fs::read(pfad) else { continue };
        ctx.add_font(FontInsert::new(
            pfad,
            FontData::from_owned(bytes),
            [egui::FontFamily::Proportional, egui::FontFamily::Monospace]
                .into_iter()
                .map(|family| InsertFontFamily { family, priority: FontPriority::Lowest })
                .collect(),
        ));
    }
}

/// Zeigt ein Modulfenster (unter Windows eigenes Fenster) als Vollbild mit Kopfzeile und „Schließen“.
/// `inhalt` erhält mit `true`, dass der Benutzer „Schließen“ getippt hat.
pub fn zeige_viewport(ctx: &egui::Context, id: egui::ViewportId, builder: egui::ViewportBuilder, mut inhalt: impl FnMut(&mut egui::Ui, bool)) {
    let flaeche = FREIE_FLAECHE.lock().unwrap_or_else(|e| e.into_inner()).unwrap_or_else(|| ctx.content_rect());
    let titel = builder.title.clone().unwrap_or_default();
    let mut geschlossen = {
        let mut zurueck = ZURUECK_SCHLIESST.lock().unwrap_or_else(|e| e.into_inner());
        *zurueck == Some(id) && zurueck.take().is_some()
    };
    egui::Window::new(titel.clone())
        .id(egui::Id::unique(id))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .movable(false)
        .fixed_rect(flaeche)
        .frame(egui::Frame::window(&ctx.global_style()).inner_margin(egui::Margin::same(4)).corner_radius(0))
        .show(ctx, |ui| {
            ui.set_min_size(flaeche.size() - egui::vec2(8.0, 8.0));
            MODULFENSTER.lock().unwrap_or_else(|e| e.into_inner()).push((id, ui.layer_id()));
            ui.horizontal(|ui| {
                ui.set_height(KOPF_HOEHE);
                let knopf = egui::Button::new(egui::RichText::new("✕ Schließen").strong()).min_size(egui::vec2(120.0, KOPF_HOEHE - 6.0));
                if ui.add(knopf).clicked() {
                    geschlossen = true;
                }
                ui.add_space(12.0);
                ui.heading(titel);
            });
            ui.separator();
            inhalt(ui, geschlossen);
        });
}

// ── JNI ───────────────────────────────────────────────────────────────────────

/// Führt `f` mit der JNI-Umgebung des aktuellen Threads und der Activity aus.
/// Lokale Referenzen werden danach freigegeben; Java-Ausnahmen werden zur Fehlermeldung.
pub(super) fn java<R>(f: impl FnOnce(&mut JNIEnv, &JObject) -> jni::errors::Result<R>) -> anyhow::Result<R> {
    let ctx = ndk_context::android_context();
    // SAFETY: ndk-context liefert die JavaVM der laufenden App
    let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) }?;
    let mut env = vm.attach_current_thread_permanently()?;
    // SAFETY: globale Referenz auf die Activity, gültig solange die App läuft
    let activity = unsafe { JObject::from_raw(ctx.context().cast()) };
    match env.with_local_frame(64, |env| f(env, &activity)) {
        Ok(v) => Ok(v),
        Err(e) => Err(anyhow::anyhow!(java_fehler(&mut env).unwrap_or_else(|| e.to_string()))),
    }
}

/// Text einer anstehenden Java-Ausnahme (und Ausnahme löschen).
pub(super) fn java_fehler(env: &mut JNIEnv) -> Option<String> {
    if !env.exception_check().ok()? {
        return None;
    }
    let ausnahme = env.exception_occurred().ok()?;
    env.exception_clear().ok()?;
    let text = env
        .with_local_frame(8, |env| -> jni::errors::Result<String> {
            let s = env.call_method(&ausnahme, "toString", "()Ljava/lang/String;", &[])?.l()?;
            Ok(env.get_string(&JString::from(s))?.into())
        })
        .ok();
    let _ = env.delete_local_ref(ausnahme);
    text
}

pub(super) fn int(env: &mut JNIEnv, obj: &JObject, methode: &str) -> jni::errors::Result<i32> {
    env.call_method(obj, methode, "()I", &[])?.i()
}

/// Rückgabe einer String-Methode; `null` ergibt einen leeren Text.
pub(super) fn string(env: &mut JNIEnv, obj: &JObject, methode: &str) -> jni::errors::Result<String> {
    let s = env.call_method(obj, methode, "()Ljava/lang/String;", &[])?.l()?;
    if s.is_null() {
        return Ok(String::new());
    }
    Ok(env.get_string(&JString::from(s))?.into())
}

pub(super) fn system_dienst<'l>(env: &mut JNIEnv<'l>, activity: &JObject, name: &str) -> jni::errors::Result<JObject<'l>> {
    let name = env.new_string(name)?;
    env.call_method(activity, "getSystemService", "(Ljava/lang/String;)Ljava/lang/Object;", &[JValue::Object(&name)])?.l()
}

/// Elemente einer Java-Collection.
pub(super) fn sammlung<'l>(env: &mut JNIEnv<'l>, coll: &JObject) -> jni::errors::Result<Vec<JObject<'l>>> {
    let arr: JObjectArray = env.call_method(coll, "toArray", "()[Ljava/lang/Object;", &[])?.l()?.into();
    let n = env.get_array_length(&arr)?;
    (0..n).map(|i| env.get_object_array_element(&arr, i)).collect()
}

pub(super) fn sdk_version(env: &mut JNIEnv) -> jni::errors::Result<i32> {
    env.get_static_field("android/os/Build$VERSION", "SDK_INT", "I")?.i()
}

/// Startet eine Activity über einen Intent mit Aktion (und optional Daten-URI samt MIME-Typ).
fn starte_activity(env: &mut JNIEnv, act: &JObject, aktion: &str, daten: Option<(&JObject, &str)>) -> jni::errors::Result<()> {
    /// Intent.FLAG_ACTIVITY_NEW_TASK | FLAG_GRANT_READ_URI_PERMISSION
    const FLAGS: i32 = 0x1000_0000 | 0x0000_0001;
    let aktion = env.new_string(aktion)?;
    let intent = env.new_object("android/content/Intent", "(Ljava/lang/String;)V", &[JValue::Object(&aktion)])?;
    if let Some((uri, mime)) = daten {
        let mime = env.new_string(mime)?;
        env.call_method(
            &intent,
            "setDataAndType",
            "(Landroid/net/Uri;Ljava/lang/String;)Landroid/content/Intent;",
            &[JValue::Object(uri), JValue::Object(&mime)],
        )?;
    }
    env.call_method(&intent, "addFlags", "(I)Landroid/content/Intent;", &[JValue::Int(FLAGS)])?;
    env.call_method(act, "startActivity", "(Landroid/content/Intent;)V", &[JValue::Object(&intent)])?;
    Ok(())
}

// ── Schnittstellen ────────────────────────────────────────────────────────────

/// Gekoppelte Bluetooth-Geräte und angeschlossene USB-Geräte.
pub fn port_liste(berechtigung_anfragen: bool) -> PortListe {
    let mut liste = PortListe::default();
    match java(|env, act| bluetooth::liste(env, act, berechtigung_anfragen)) {
        Ok(Ok(mut ports)) => liste.ports.append(&mut ports),
        Ok(Err(hinweis)) => liste.hinweise.push(hinweis),
        Err(e) => liste.hinweise.push(format!("Bluetooth: {e:#}")),
    }
    match java(usb::liste) {
        Ok(mut ports) => liste.ports.append(&mut ports),
        Err(e) => liste.hinweise.push(format!("USB: {e:#}")),
    }
    liste
}

/// Öffnet ein Bluetooth- oder USB-Gerät; kann einige Sekunden dauern (nicht im UI-Thread rufen).
pub fn oeffne_port(p: &PortParameter) -> Result<Box<dyn SeriellerPort>, String> {
    if let Some(adresse) = p.name.strip_prefix(BT_PRAEFIX) {
        bluetooth::oeffne(adresse, p.timeout)
    } else if p.name.starts_with(USB_PRAEFIX) {
        usb::oeffne(p)
    } else {
        Err(format!("Schnittstelle „{}“ gibt es unter Android nicht – bitte Bluetooth- oder USB-Gerät wählen.", p.name))
    }
}

/// Öffnet die Bluetooth-Einstellungen von Android (Geräte koppeln).
pub fn bluetooth_einstellungen() -> Result<(), String> {
    java(|env, act| starte_activity(env, act, "android.settings.BLUETOOTH_SETTINGS", None))
        .map_err(|e| format!("Bluetooth-Einstellungen konnten nicht geöffnet werden: {e:#}"))
}

// ── Dateien ───────────────────────────────────────────────────────────────────

/// MIME-Typ nach der Dateiendung.
fn mime_typ(pfad: &Path) -> &'static str {
    match pfad.extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref() {
        Some("pdf") => "application/pdf",
        Some("rtf") => "application/rtf",
        Some("csv") => "text/csv",
        Some("txt" | "log" | "kor") => "text/plain",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("dxf") => "image/vnd.dxf",
        _ => "*/*",
    }
}

/// Öffnet eine Datei mit einer passenden App. Bis Android 10 über den Dateipfad; ab Android 11 dürfen andere
/// Apps den App-Speicher nicht lesen, die Datei wird dann vorher nach „Download/Feldbuch“ kopiert.
pub fn oeffne_datei(pfad: &Path) -> Result<(), String> {
    /// Android 11
    const SDK_R: i32 = 30;
    let mut ziel = pfad.to_path_buf();
    let sdk = java(|env, _| sdk_version(env)).unwrap_or(0);
    if sdk >= SDK_R && pfad.is_file() {
        let ordner = PathBuf::from("/sdcard/Download/Feldbuch");
        let kopie = ordner.join(pfad.file_name().unwrap_or_default());
        if std::fs::create_dir_all(&ordner).and_then(|()| std::fs::copy(pfad, &kopie)).is_ok() {
            ziel = kopie;
        }
    }
    let text = ziel.to_string_lossy().into_owned();
    let mime = if ziel.is_dir() { "resource/folder" } else { mime_typ(&ziel) };
    java(|env, act| {
        // Datei-URIs erlauben (sonst FileUriExposedException ab Android 7)
        let builder = env.new_object("android/os/StrictMode$VmPolicy$Builder", "()V", &[])?;
        let policy = env.call_method(&builder, "build", "()Landroid/os/StrictMode$VmPolicy;", &[])?.l()?;
        env.call_static_method("android/os/StrictMode", "setVmPolicy", "(Landroid/os/StrictMode$VmPolicy;)V", &[JValue::Object(&policy)])?;
        let pfad_text = env.new_string(&text)?;
        let datei = env.new_object("java/io/File", "(Ljava/lang/String;)V", &[JValue::Object(&pfad_text)])?;
        let uri = env.call_static_method("android/net/Uri", "fromFile", "(Ljava/io/File;)Landroid/net/Uri;", &[JValue::Object(&datei)])?.l()?;
        starte_activity(env, act, "android.intent.action.VIEW", Some((&uri, mime)))
    })
    .map_err(|e| format!("Keine App zum Öffnen von {} gefunden ({e:#}).\nDie Datei liegt unter {text}.", ziel.display()))
}

// ── Passwörter ────────────────────────────────────────────────────────────────

/// Datei im privaten App-Speicher (für andere Apps ohne Root nicht lesbar), je Zeile Dienst, Benutzer, Passwort.
fn passwort_datei() -> PathBuf {
    crate::grundlagen::pfade::benutzer_get("zugaenge.txt")
}

fn lese_passwoerter() -> Vec<(String, String, String)> {
    std::fs::read_to_string(passwort_datei())
        .unwrap_or_default()
        .lines()
        .filter_map(|z| {
            let mut teile = z.splitn(3, '\t');
            Some((teile.next()?.to_string(), teile.next()?.to_string(), teile.next()?.to_string()))
        })
        .collect()
}

pub fn passwort_laden(dienst: &str, benutzer: &str) -> Option<String> {
    if benutzer.is_empty() {
        return None;
    }
    lese_passwoerter().into_iter().find(|(d, b, _)| d == dienst && b == benutzer).map(|(_, _, p)| p)
}

pub fn passwort_speichern(dienst: &str, benutzer: &str, passwort: &str) -> anyhow::Result<()> {
    use anyhow::Context;
    if benutzer.is_empty() || passwort.is_empty() || [dienst, benutzer, passwort].iter().any(|t| t.contains(['\t', '\n'])) {
        return Ok(());
    }
    let mut alle: Vec<_> = lese_passwoerter().into_iter().filter(|(d, b, _)| !(d == dienst && b == benutzer)).collect();
    alle.push((dienst.to_string(), benutzer.to_string(), passwort.to_string()));
    let text: String = alle.iter().map(|(d, b, p)| format!("{d}\t{b}\t{p}\n")).collect();
    let pfad = passwort_datei();
    if let Some(ordner) = pfad.parent() {
        std::fs::create_dir_all(ordner)?;
    }
    std::fs::write(&pfad, text).context("Passwort konnte nicht gespeichert werden")
}

// ── Töne ──────────────────────────────────────────────────────────────────────

/// Tongenerator (AudioManager.STREAM_MUSIC), einmal angelegt.
static TONGENERATOR: Mutex<Option<GlobalRef>> = Mutex::new(None);

/// Spielt einen Ton über den ToneGenerator von Android (nicht blockierend).
pub fn spiele_ton(ton: Ton) {
    /// AudioManager.STREAM_MUSIC und Lautstärke (0–100)
    const STROM: i32 = 3;
    const LAUTSTAERKE: i32 = 90;
    /// ToneGenerator.TONE_PROP_BEEP, _ACK, _NACK
    const BEEP: i32 = 24;
    const ACK: i32 = 25;
    const NACK: i32 = 26;
    let (art, ms) = match ton {
        Ton::Bestaetigung => (ACK, 300),
        Ton::Fehler => (NACK, 400),
        Ton::Klick => (BEEP, 60),
        Ton::Fix => (BEEP, 250),
        Ton::Verloren => (NACK, 500),
        Ton::Fertig => (ACK, 400),
    };
    let mut generator = TONGENERATOR.lock().unwrap_or_else(|e| e.into_inner());
    let ergebnis = java(|env, _| {
        if generator.is_none() {
            let g = env.new_object("android/media/ToneGenerator", "(II)V", &[JValue::Int(STROM), JValue::Int(LAUTSTAERKE)])?;
            *generator = Some(env.new_global_ref(g)?);
        }
        if let Some(g) = generator.as_ref() {
            env.call_method(g.as_obj(), "startTone", "(II)Z", &[JValue::Int(art), JValue::Int(ms)])?;
        }
        Ok(())
    });
    if let Err(e) = ergebnis {
        log::warn!("Ton: {e:#}");
    }
}
