// Zweck:    Prüfwerkzeug (nur Debug-Build): öffnet über die Umgebungsvariable FELDBUCH_FOTO="<Modul>=<datei.png>" ein
//           Modul (Name wie im Menü, z. B. „Rechenparameter“ oder „Freie Stationierung“), macht nach einigen Frames
//           ein Bildschirmfoto des betreffenden Fensters und beendet das Programm. Damit lässt sich die Oberfläche ohne
//           Mausbedienung begutachten. FELDBUCH_FOTO_GROESSE="<breite>x<höhe>" legt die Fenstergröße in Punkten fest,
//           FELDBUCH_FOTO_ZOOM="1.5" die Skalierung (z. B. 150 % wie unter Windows eingestellt).
// Hardware: keine
// Autor:    Johann Gerner

use std::path::PathBuf;
use std::sync::Mutex;

use eframe::egui;

/// Frames bis zum Foto (Layout und Bilder sollen sich gesetzt haben).
const FRAMES_BIS_FOTO: u32 = 20;
/// Kennung des Hauptfensters (Module mit eigenem Fenster haben ihre Viewport-Kennung).
pub const HAUPTFENSTER: &str = "haupt";

/// Ein Fotoauftrag.
struct Fotoauftrag {
    modul: String,
    datei: PathBuf,
    frames: u32,
    angefordert: bool,
    geoeffnet: bool,
}

static AUFTRAG: Mutex<Option<Fotoauftrag>> = Mutex::new(None);

/// Liest den Auftrag aus der Umgebung (nur im Debug-Build).
pub fn starte_aus_umgebung() {
    if !cfg!(debug_assertions) {
        return;
    }
    let Some((modul, datei)) = std::env::var("FELDBUCH_FOTO").ok().and_then(|w| w.split_once('=').map(|(a, b)| (a.trim().to_string(), PathBuf::from(b.trim())))) else {
        return;
    };
    if let Ok(mut a) = AUFTRAG.lock() {
        *a = Some(Fotoauftrag { modul, datei, frames: 0, angefordert: false, geoeffnet: false });
    }
}

/// Fenstergröße aus FELDBUCH_FOTO_GROESSE, solange ein Fotoauftrag läuft.
pub fn fenstergroesse() -> Option<[f32; 2]> {
    AUFTRAG.lock().ok()?.as_ref()?;
    let wert = std::env::var("FELDBUCH_FOTO_GROESSE").ok()?;
    let (b, h) = wert.split_once('x')?;
    Some([b.trim().parse().ok()?, h.trim().parse().ok()?])
}

/// Skalierung aus FELDBUCH_FOTO_ZOOM, solange ein Fotoauftrag läuft.
pub fn zoom() -> Option<f32> {
    AUFTRAG.lock().ok()?.as_ref()?;
    std::env::var("FELDBUCH_FOTO_ZOOM").ok()?.trim().parse().ok()
}

/// Läuft ein Auftrag für ein Modul mit eigenem Fenster? Dann wird es ins Hauptfenster eingebettet, denn eframe
/// fotografiert nur Fenster mit eigenem Zeichendurchlauf.
pub fn modulfenster() -> bool {
    AUFTRAG.lock().ok().and_then(|a| a.as_ref().map(|a| ziel(&a.modul) != HAUPTFENSTER)).unwrap_or(false)
}

/// Einmal: der Name des zu öffnenden Moduls (`Start` = Hauptmenü, es wird nichts geöffnet).
pub fn zu_oeffnen() -> Option<String> {
    let mut a = AUFTRAG.lock().ok()?;
    let a = a.as_mut()?;
    if a.geoeffnet {
        return None;
    }
    a.geoeffnet = true;
    Some(a.modul.clone()).filter(|m| m != "Start")
}

/// Kennung des Fensters, das fotografiert wird.
fn ziel(modul: &str) -> &'static str {
    match modul {
        "Freie Stationierung" => "freie_stationierung",
        "Polarpunkte" => "polarpunkte",
        "GNSS-Vermessung" => "gnss_vermessung",
        "DXF-Viewer" => "dxf_viewer",
        _ => HAUPTFENSTER,
    }
}

/// Ein Frame im Fenster `kennung`; nach dem Speichern des Fotos endet das Programm.
pub fn schritt(ctx: &egui::Context, kennung: &str) {
    let Ok(mut sperre) = AUFTRAG.lock() else {
        return;
    };
    let Some(a) = sperre.as_mut().filter(|a| ziel(&a.modul) == kennung) else {
        return;
    };
    a.frames += 1;
    if a.frames >= FRAMES_BIS_FOTO && !a.angefordert {
        let datei = a.datei.clone();
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |bild| {
            let [b, h] = bild.size;
            let rohdaten: Vec<u8> = bild.pixels.iter().flat_map(|p| p.to_array()).collect();
            match image::RgbaImage::from_raw(b as u32, h as u32, rohdaten).map(|png| png.save(&datei)) {
                Some(Ok(())) => {}
                Some(Err(fehler)) => eprintln!("Foto konnte nicht gespeichert werden: {fehler}"),
                None => eprintln!("Foto: ungültige Bildgröße"),
            }
            // Prüfwerkzeug: sofort beenden (das reguläre Schließen wartet sonst auf Geräte und Fenster)
            std::process::exit(0);
        })));
        a.angefordert = true;
    }
    ctx.request_repaint();
}
