// Zweck:    USB-OTG unter Android: CDC-ACM-Geräte (z. B. u-blox ZED-F9P) und USB-Seriell-Adapter mit den Chips
//           FTDI (FT232R/FT2232/FT-X), Silicon Labs CP210x, Prolific PL2303 und WCH CH340/CH341.
//           Gerätesuche, Berechtigung und Öffnen über die Android-USB-API (JNI); Steuer- und Datenübertragungen
//           laufen per usbdevfs-ioctl direkt auf dem Dateideskriptor (Zeitüberschreitung bleibt erkennbar).
//           Die Einrichtungsfolgen der Chips entsprechen den Linux-Treibern bzw. usb-serial-for-android.
// Hardware: Android-Gerät mit USB-Host (OTG), RS-232-Kabel mit USB-Seriell-Adapter, GNSS-Empfänger an USB
// Autor:    Johann Gerner

use super::{USB_PRAEFIX, int, java, sammlung, string, system_dienst};
use crate::plattform::{Paritaet, PortInfo, PortParameter, SeriellerPort, Stoppbits};
use jni::JNIEnv;
use jni::objects::{GlobalRef, JByteArray, JObject, JValue};
use std::io::{self, Read, Write};
use std::sync::Arc;
use std::time::{Duration, Instant};

const USB_CLASS_COMM: i32 = 2;
const USB_CLASS_CDC_DATA: i32 = 10;
const USB_ENDPOINT_XFER_BULK: i32 = 2;
const USB_DIR_IN: i32 = 0x80;
/// PendingIntent.FLAG_MUTABLE (das System trägt das Gerät in den Intent ein)
const FLAG_MUTABLE: i32 = 0x0200_0000;
const BERECHTIGUNG_AKTION: &str = "de.jgerner.feldbuch.USB_PERMISSION";
/// Zeitlimit der Steuerübertragungen [ms]
const STEUER_TIMEOUT_MS: u32 = 1000;
const SCHREIB_TIMEOUT_MS: u32 = 2000;
const SCHREIB_BLOCK: usize = 16 * 1024;

/// Herstellerkennungen der unterstützten Adapter-Chips.
const VID_FTDI: u16 = 0x0403;
const VID_SILABS: u16 = 0x10C4;
const VID_PROLIFIC: u16 = 0x067B;
const VID_ATEN: u16 = 0x0557;
const VID_WCH: u16 = 0x1A86;

/// Art des USB-Geräts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Chip {
    Cdc,
    Ftdi,
    Cp210x,
    Pl2303,
    Ch34x,
}

impl Chip {
    fn name(self) -> &'static str {
        match self {
            Chip::Cdc => "CDC",
            Chip::Ftdi => "FTDI",
            Chip::Cp210x => "CP210x",
            Chip::Pl2303 => "PL2303",
            Chip::Ch34x => "CH34x",
        }
    }
}

/// Erkennt den Chip an der Herstellerkennung; Geräte mit CDC-Datenschnittstelle gelten als CDC.
fn erkenne(vid: u16, hat_cdc: bool) -> Option<Chip> {
    match vid {
        VID_FTDI => Some(Chip::Ftdi),
        VID_SILABS => Some(Chip::Cp210x),
        VID_PROLIFIC | VID_ATEN => Some(Chip::Pl2303),
        VID_WCH if !hat_cdc => Some(Chip::Ch34x),
        _ if hat_cdc => Some(Chip::Cdc),
        _ => None,
    }
}

// ── usbdevfs ──────────────────────────────────────────────────────────────────

/// struct usbdevfs_ctrltransfer aus <linux/usbdevice_fs.h>
#[repr(C)]
struct SteuerUebertragung {
    request_type: u8,
    request: u8,
    value: u16,
    index: u16,
    length: u16,
    timeout: u32,
    data: *mut libc::c_void,
}

/// struct usbdevfs_bulktransfer
#[repr(C)]
struct BulkUebertragung {
    ep: libc::c_uint,
    len: libc::c_uint,
    timeout: libc::c_uint,
    data: *mut libc::c_void,
}

/// _IOWR('U', nr, typ)
const fn iowr(nr: u32, groesse: usize) -> u32 {
    (3 << 30) | ((groesse as u32) << 16) | ((b'U' as u32) << 8) | nr
}
const USBDEVFS_CONTROL: u32 = iowr(0, std::mem::size_of::<SteuerUebertragung>());
const USBDEVFS_BULK: u32 = iowr(2, std::mem::size_of::<BulkUebertragung>());

fn ioctl_fehler() -> io::Error {
    let e = io::Error::last_os_error();
    if e.raw_os_error() == Some(libc::ETIMEDOUT) {
        return io::Error::new(io::ErrorKind::TimedOut, e);
    }
    e
}

/// Steuerübertragung; bei IN-Anfragen (`typ & 0x80`) wird `daten` gefüllt.
fn steuer(fd: i32, typ: u8, anfrage: u8, wert: u16, index: u16, daten: &mut [u8]) -> io::Result<usize> {
    let mut t = SteuerUebertragung {
        request_type: typ,
        request: anfrage,
        value: wert,
        index,
        length: daten.len() as u16,
        timeout: STEUER_TIMEOUT_MS,
        data: if daten.is_empty() { std::ptr::null_mut() } else { daten.as_mut_ptr().cast() },
    };
    // SAFETY: `daten` ist für die Dauer des Aufrufs gültig und `length` lang; `fd` gehört zur offenen Verbindung.
    let r = unsafe { libc::ioctl(fd, USBDEVFS_CONTROL as _, &mut t as *mut SteuerUebertragung) };
    if r < 0 {
        return Err(ioctl_fehler());
    }
    Ok(r as usize)
}

fn bulk(fd: i32, ep: u8, daten: *mut u8, len: usize, timeout_ms: u32) -> io::Result<usize> {
    let mut t = BulkUebertragung { ep: libc::c_uint::from(ep), len: len as libc::c_uint, timeout: timeout_ms, data: daten.cast() };
    // SAFETY: `daten` zeigt auf einen gültigen Puffer der Länge `len`; `fd` gehört zur offenen Verbindung,
    // die über das Arc mindestens so lange lebt wie dieser Aufruf.
    let r = unsafe { libc::ioctl(fd, USBDEVFS_BULK as _, &mut t as *mut BulkUebertragung) };
    if r < 0 {
        return Err(ioctl_fehler());
    }
    Ok(r as usize)
}

// ── Gerätesuche ───────────────────────────────────────────────────────────────

fn usb_manager<'l>(env: &mut JNIEnv<'l>, act: &JObject) -> jni::errors::Result<JObject<'l>> {
    system_dienst(env, act, "usb")
}

fn geraete<'l>(env: &mut JNIEnv<'l>, mgr: &JObject) -> jni::errors::Result<Vec<JObject<'l>>> {
    let tabelle = env.call_method(mgr, "getDeviceList", "()Ljava/util/HashMap;", &[])?.l()?;
    let werte = env.call_method(&tabelle, "values", "()Ljava/util/Collection;", &[])?.l()?;
    sammlung(env, &werte)
}

fn kennung(env: &mut JNIEnv, geraet: &JObject) -> jni::errors::Result<(u16, u16)> {
    Ok((int(env, geraet, "getVendorId")? as u16, int(env, geraet, "getProductId")? as u16))
}

fn schnittstelle<'l>(env: &mut JNIEnv<'l>, geraet: &JObject, i: i32) -> jni::errors::Result<JObject<'l>> {
    env.call_method(geraet, "getInterface", "(I)Landroid/hardware/usb/UsbInterface;", &[JValue::Int(i)])?.l()
}

/// Bulk-Endpunkte (ein, aus, Paketgröße ein) einer Schnittstelle.
fn bulk_endpunkte(env: &mut JNIEnv, iface: &JObject) -> jni::errors::Result<Option<(u8, u8, usize)>> {
    let (mut ein, mut aus, mut paket) = (None, None, 64);
    for i in 0..int(env, iface, "getEndpointCount")? {
        let ep = env.call_method(iface, "getEndpoint", "(I)Landroid/hardware/usb/UsbEndpoint;", &[JValue::Int(i)])?.l()?;
        if int(env, &ep, "getType")? != USB_ENDPOINT_XFER_BULK {
            continue;
        }
        let adresse = int(env, &ep, "getAddress")? as u8;
        if int(env, &ep, "getDirection")? == USB_DIR_IN {
            ein = ein.or(Some(adresse));
            paket = int(env, &ep, "getMaxPacketSize")?.clamp(8, 1024) as usize;
        } else {
            aus = aus.or(Some(adresse));
        }
    }
    Ok(ein.zip(aus).map(|(e, a)| (e, a, paket)))
}

/// Hat das Gerät eine CDC-Datenschnittstelle mit Bulk-Endpunkten?
fn hat_cdc(env: &mut JNIEnv, geraet: &JObject) -> jni::errors::Result<bool> {
    for i in 0..int(env, geraet, "getInterfaceCount")? {
        let iface = schnittstelle(env, geraet, i)?;
        if int(env, &iface, "getInterfaceClass")? == USB_CLASS_CDC_DATA && bulk_endpunkte(env, &iface)?.is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Angeschlossene USB-Geräte.
pub(super) fn liste(env: &mut JNIEnv, act: &JObject) -> jni::errors::Result<Vec<PortInfo>> {
    let mgr = usb_manager(env, act)?;
    let mut ports = Vec::new();
    for geraet in geraete(env, &mgr)? {
        let (vid, pid) = kennung(env, &geraet)?;
        let mut name = string(env, &geraet, "getProductName")?;
        if name.is_empty() {
            name = "Gerät".into();
        }
        let cdc = hat_cdc(env, &geraet)?;
        let beschreibung = match erkenne(vid, cdc) {
            Some(Chip::Cdc) => format!("USB {name}"),
            Some(chip) => format!("USB {name} ({})", chip.name()),
            None => format!("USB {name} – nicht unterstützt"),
        };
        ports.push(PortInfo { name: format!("{USB_PRAEFIX}{vid:04x}:{pid:04x}"), beschreibung });
    }
    Ok(ports)
}

// ── Öffnen ────────────────────────────────────────────────────────────────────

fn frage_berechtigung(env: &mut JNIEnv, act: &JObject, mgr: &JObject, geraet: &JObject) -> jni::errors::Result<()> {
    let aktion = env.new_string(BERECHTIGUNG_AKTION)?;
    let intent = env.new_object("android/content/Intent", "(Ljava/lang/String;)V", &[JValue::Object(&aktion)])?;
    let paket = env.call_method(act, "getPackageName", "()Ljava/lang/String;", &[])?.l()?;
    // mit Paketangabe gilt der Intent als explizit (Pflicht für FLAG_MUTABLE ab Android 14)
    env.call_method(&intent, "setPackage", "(Ljava/lang/String;)Landroid/content/Intent;", &[JValue::Object(&paket)])?;
    let pending = env
        .call_static_method(
            "android/app/PendingIntent",
            "getBroadcast",
            "(Landroid/content/Context;ILandroid/content/Intent;I)Landroid/app/PendingIntent;",
            &[JValue::Object(act), JValue::Int(0), JValue::Object(&intent), JValue::Int(FLAG_MUTABLE)],
        )?
        .l()?;
    env.call_method(
        mgr,
        "requestPermission",
        "(Landroid/hardware/usb/UsbDevice;Landroid/app/PendingIntent;)V",
        &[JValue::Object(geraet), JValue::Object(&pending)],
    )?;
    Ok(())
}

/// Ergebnis des Öffnens im JNI-Teil.
struct Geoeffnet {
    verbindung: Verbindung,
    chip: Chip,
    /// Nummer der CDC-Steuerschnittstelle bzw. der Datenschnittstelle des Adapters
    steuer_iface: u16,
    /// Gerätebeschreibung (für die PL2303-Typerkennung)
    deskriptor: Vec<u8>,
}

fn oeffne_jni(env: &mut JNIEnv, act: &JObject, vid: u16, pid: u16) -> jni::errors::Result<Result<Geoeffnet, String>> {
    let mgr = usb_manager(env, act)?;
    let mut gefunden = None;
    for geraet in geraete(env, &mgr)? {
        if kennung(env, &geraet)? == (vid, pid) {
            gefunden = Some(geraet);
            break;
        }
    }
    let Some(geraet) = gefunden else {
        return Ok(Err(format!("USB-Gerät {vid:04x}:{pid:04x} ist nicht angeschlossen")));
    };
    if !env.call_method(&mgr, "hasPermission", "(Landroid/hardware/usb/UsbDevice;)Z", &[JValue::Object(&geraet)])?.z()? {
        frage_berechtigung(env, act, &mgr, &geraet)?;
        return Ok(Err("USB-Zugriff bitte im Android-Dialog erlauben und dann erneut verbinden.".into()));
    }
    let cdc = hat_cdc(env, &geraet)?;
    let Some(chip) = erkenne(vid, cdc) else {
        return Ok(Err(format!("USB-Gerät {vid:04x}:{pid:04x} wird nicht unterstützt (kein CDC, FTDI, CP210x, PL2303 oder CH34x)")));
    };
    // Schnittstellen: CDC = Steuer- und Datenschnittstelle, Adapter = erste mit Bulk-Endpunkten
    let mut zu_belegen = Vec::new();
    let mut endpunkte = None;
    let mut steuer_iface = 0u16;
    for i in 0..int(env, &geraet, "getInterfaceCount")? {
        let iface = schnittstelle(env, &geraet, i)?;
        let klasse = int(env, &iface, "getInterfaceClass")?;
        let nummer = int(env, &iface, "getId")? as u16;
        if chip == Chip::Cdc {
            if klasse == USB_CLASS_COMM && zu_belegen.is_empty() {
                steuer_iface = nummer;
                zu_belegen.push(iface);
            } else if klasse == USB_CLASS_CDC_DATA && endpunkte.is_none() {
                endpunkte = bulk_endpunkte(env, &iface)?;
                if endpunkte.is_some() {
                    zu_belegen.push(iface);
                }
            }
        } else if endpunkte.is_none() {
            endpunkte = bulk_endpunkte(env, &iface)?;
            if endpunkte.is_some() {
                steuer_iface = nummer;
                zu_belegen.push(iface);
            }
        }
    }
    let Some((ep_ein, ep_aus, paket)) = endpunkte else {
        return Ok(Err("USB-Gerät hat keine passenden Datenendpunkte".into()));
    };
    let conn = env
        .call_method(&mgr, "openDevice", "(Landroid/hardware/usb/UsbDevice;)Landroid/hardware/usb/UsbDeviceConnection;", &[JValue::Object(&geraet)])?
        .l()?;
    if conn.is_null() {
        return Ok(Err("USB-Gerät ließ sich nicht öffnen".into()));
    }
    let mut belegt = Vec::new();
    for iface in &zu_belegen {
        // force: einen Kerneltreiber abkoppeln
        let ok = env.call_method(&conn, "claimInterface", "(Landroid/hardware/usb/UsbInterface;Z)Z", &[JValue::Object(iface), JValue::Bool(1)])?.z()?;
        if !ok {
            env.call_method(&conn, "close", "()V", &[])?;
            return Ok(Err("USB-Schnittstelle ist belegt".into()));
        }
        belegt.push(env.new_global_ref(iface)?);
    }
    let roh: JByteArray = env.call_method(&conn, "getRawDescriptors", "()[B", &[])?.l()?.into();
    let deskriptor = if roh.is_null() { Vec::new() } else { env.convert_byte_array(&roh)? };
    let fd = int(env, &conn, "getFileDescriptor")?;
    Ok(Ok(Geoeffnet {
        verbindung: Verbindung { conn: env.new_global_ref(&conn)?, ifaces: belegt, fd, ep_ein, ep_aus, paket, ftdi: chip == Chip::Ftdi },
        chip,
        steuer_iface,
        deskriptor,
    }))
}

/// Öffnet ein USB-Gerät (`usb:VID:PID`) und stellt die Leitungsparameter ein.
pub(super) fn oeffne(p: &PortParameter) -> Result<Box<dyn SeriellerPort>, String> {
    let rest = p.name.strip_prefix(USB_PRAEFIX).unwrap_or_default();
    let (vid, pid) = rest
        .split_once(':')
        .and_then(|(v, p)| Some((u16::from_str_radix(v, 16).ok()?, u16::from_str_radix(p, 16).ok()?)))
        .ok_or_else(|| format!("ungültige USB-Kennung {}", p.name))?;
    let g = java(|env, act| oeffne_jni(env, act, vid, pid)).map_err(|e| format!("USB: {e:#}"))??;
    let fd = g.verbindung.fd;
    richte_ein(fd, g.chip, g.steuer_iface, &g.deskriptor, p).map_err(|e| format!("USB-{}: Einrichten fehlgeschlagen: {e}", g.chip.name()))?;
    log::info!("USB {vid:04x}:{pid:04x} ({}) geöffnet, {} Bd", g.chip.name(), p.baud);
    let paket = g.verbindung.paket;
    Ok(Box::new(Port { verbindung: Arc::new(g.verbindung), puffer: vec![0; paket], pos: 0, len: 0, timeout: p.timeout }))
}

// ── Einrichten der Chips ──────────────────────────────────────────────────────

const AUS_HERSTELLER: u8 = 0x40;
const EIN_HERSTELLER: u8 = 0xC0;
const AUS_KLASSE_IFACE: u8 = 0x21;
const AUS_HERSTELLER_IFACE: u8 = 0x41;

fn aus(fd: i32, typ: u8, anfrage: u8, wert: u16, index: u16, daten: &[u8]) -> io::Result<()> {
    let mut kopie = daten.to_vec();
    steuer(fd, typ, anfrage, wert, index, &mut kopie).map(|_| ())
}

fn ein(fd: i32, anfrage: u8, wert: u16, index: u16, len: usize) -> io::Result<Vec<u8>> {
    let mut daten = vec![0; len];
    let n = steuer(fd, EIN_HERSTELLER, anfrage, wert, index, &mut daten)?;
    daten.truncate(n);
    Ok(daten)
}

/// DTR/RTS: ohne Vorgabe beide gesetzt (wie Terminalprogramme).
fn leitungen(p: &PortParameter) -> (bool, bool) {
    (p.dtr.unwrap_or(true), p.rts.unwrap_or(true))
}

/// CDC SET_LINE_CODING: Baudrate, Stoppbits, Parität, Datenbits.
fn cdc_leitung(fd: i32, iface: u16, p: &PortParameter) -> io::Result<()> {
    let mut kodierung = p.baud.to_le_bytes().to_vec();
    kodierung.push(if p.stoppbits == Stoppbits::Zwei { 2 } else { 0 });
    kodierung.push(match p.paritaet {
        Paritaet::Keine => 0,
        Paritaet::Ungerade => 1,
        Paritaet::Gerade => 2,
    });
    kodierung.push(p.datenbits);
    aus(fd, AUS_KLASSE_IFACE, 0x20, 0, iface, &kodierung)?;
    let (dtr, rts) = leitungen(p);
    aus(fd, AUS_KLASSE_IFACE, 0x22, u16::from(dtr) | (u16::from(rts) << 1), iface, &[])
}

fn richte_ein(fd: i32, chip: Chip, iface: u16, deskriptor: &[u8], p: &PortParameter) -> io::Result<()> {
    match chip {
        Chip::Cdc => cdc_leitung(fd, iface, p),
        Chip::Ftdi => ftdi(fd, iface, deskriptor, p),
        Chip::Cp210x => cp210x(fd, iface, p),
        Chip::Pl2303 => pl2303(fd, deskriptor, p),
        Chip::Ch34x => ch34x(fd, p),
    }
}

/// FTDI-Baudratenteiler (Wert, Index) für FT232R/FT2232/FT-X: Basistakt 3 MHz, Achtelschritte.
fn ftdi_teiler(baud: u32) -> io::Result<(u16, u16)> {
    let (teiler, unter) = if baud > 2_500_000 {
        (0, 0)
    } else if baud > 1_750_000 {
        (1, 0)
    } else {
        let t = ((48_000_000 / baud.max(1)) + 1) >> 1;
        let (teiler, unter) = (t >> 3, t & 7);
        if teiler > 0x3FFF {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("Baudrate {baud} zu klein")));
        }
        (teiler, unter)
    };
    // Bits 14–16 kodieren den Bruchteil (0, 1/2, 1/4, 1/8, 3/8, 5/8, 3/4, 7/8)
    let (oben, index): (u32, u16) = match unter {
        0 => (0, 0),
        4 => (0x4000, 0),
        2 => (0x8000, 0),
        1 => (0xC000, 0),
        3 => (0, 1),
        5 => (0x4000, 1),
        6 => (0x8000, 1),
        _ => (0xC000, 1),
    };
    Ok(((teiler | oben) as u16, index))
}

fn ftdi(fd: i32, iface: u16, deskriptor: &[u8], p: &PortParameter) -> io::Result<()> {
    let port = iface + 1;
    // Mehrkanalchips (FT2232/FT4232, bcdDevice ≥ 0x0500 bzw. 0x0700/0x0800) tragen den Kanal im Baudraten-Index
    let bcd_device = deskriptor.get(12..14).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
    let mehrkanal = matches!(bcd_device, 0x0500 | 0x0700 | 0x0800 | 0x0900);
    aus(fd, AUS_HERSTELLER, 0, 0, port, &[])?; // Reset
    let (wert, index) = ftdi_teiler(p.baud)?;
    let index = if mehrkanal { (index << 8) | port } else { index };
    aus(fd, AUS_HERSTELLER, 3, wert, index, &[])?;
    let paritaet: u16 = match p.paritaet {
        Paritaet::Keine => 0,
        Paritaet::Ungerade => 1,
        Paritaet::Gerade => 2,
    };
    let stopp: u16 = if p.stoppbits == Stoppbits::Zwei { 2 } else { 0 };
    aus(fd, AUS_HERSTELLER, 4, u16::from(p.datenbits) | (paritaet << 8) | (stopp << 11), port, &[])?;
    aus(fd, AUS_HERSTELLER, 2, 0, port, &[])?; // keine Flusskontrolle
    let (dtr, rts) = leitungen(p);
    aus(fd, AUS_HERSTELLER, 1, if dtr { 0x0101 } else { 0x0100 }, port, &[])?;
    aus(fd, AUS_HERSTELLER, 1, if rts { 0x0202 } else { 0x0200 }, port, &[])?;
    // kurze Latenz: Antworten des Tachymeters kommen schneller an
    aus(fd, AUS_HERSTELLER, 9, 4, port, &[])?;
    aus(fd, AUS_HERSTELLER, 0, 1, port, &[])?; // Empfangspuffer leeren
    Ok(())
}

fn cp210x(fd: i32, iface: u16, p: &PortParameter) -> io::Result<()> {
    aus(fd, AUS_HERSTELLER_IFACE, 0x00, 1, iface, &[])?; // IFC_ENABLE
    aus(fd, AUS_HERSTELLER_IFACE, 0x1E, 0, iface, &p.baud.to_le_bytes())?; // SET_BAUDRATE
    let paritaet: u16 = match p.paritaet {
        Paritaet::Keine => 0,
        Paritaet::Ungerade => 1,
        Paritaet::Gerade => 2,
    };
    let stopp: u16 = if p.stoppbits == Stoppbits::Zwei { 2 } else { 0 };
    aus(fd, AUS_HERSTELLER_IFACE, 0x03, stopp | (paritaet << 4) | (u16::from(p.datenbits) << 8), iface, &[])?; // SET_LINE_CTL
    let (dtr, rts) = leitungen(p);
    aus(fd, AUS_HERSTELLER_IFACE, 0x07, 0x0300 | u16::from(dtr) | (u16::from(rts) << 1), iface, &[])?; // SET_MHS
    aus(fd, AUS_HERSTELLER_IFACE, 0x12, 0x0F, iface, &[]) // Puffer leeren
}

fn pl2303(fd: i32, d: &[u8], p: &PortParameter) -> io::Result<()> {
    let geraeteklasse = d.get(4).copied().unwrap_or(0);
    let paket0 = d.get(7).copied().unwrap_or(64);
    let bcd_usb = d.get(2..4).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
    let bcd_device = d.get(12..14).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
    let typ01 = geraeteklasse == 0x02 || paket0 != 64;
    let typ_t = !typ01 && (bcd_device == 0x300 && bcd_usb == 0x200 || bcd_device == 0x500);
    // HXN (PL2303GC/GS/GT …) beantwortet die alte Statusabfrage nicht
    let hxn = !typ01 && !typ_t && bcd_usb == 0x200 && ein(fd, 0x01, 0x8080, 0, 1).is_err();
    if hxn {
        aus(fd, AUS_HERSTELLER, 0x80, 0x07, 0x03, &[])?; // Puffer leeren
    } else {
        aus(fd, AUS_HERSTELLER, 0x01, 8, 0, &[])?;
        aus(fd, AUS_HERSTELLER, 0x01, 9, 0, &[])?;
        // Einrichtungsfolge des Herstellers
        let _ = ein(fd, 0x01, 0x8484, 0, 1);
        aus(fd, AUS_HERSTELLER, 0x01, 0x0404, 0, &[])?;
        let _ = ein(fd, 0x01, 0x8484, 0, 1);
        let _ = ein(fd, 0x01, 0x8383, 0, 1);
        let _ = ein(fd, 0x01, 0x8484, 0, 1);
        aus(fd, AUS_HERSTELLER, 0x01, 0x0404, 1, &[])?;
        let _ = ein(fd, 0x01, 0x8484, 0, 1);
        let _ = ein(fd, 0x01, 0x8383, 0, 1);
        aus(fd, AUS_HERSTELLER, 0x01, 0, 1, &[])?;
        aus(fd, AUS_HERSTELLER, 0x01, 1, 0, &[])?;
        aus(fd, AUS_HERSTELLER, 0x01, 2, if typ01 { 0x24 } else { 0x44 }, &[])?;
    }
    cdc_leitung(fd, 0, p)
}

/// CH34x-Baudrate: Vorteiler und Faktor.
fn ch34x_baud(fd: i32, baud: u32) -> io::Result<()> {
    let (mut faktor, mut teiler): (u64, u16) = if baud == 921_600 {
        (0xF300, 7)
    } else {
        (1_532_620_800 / u64::from(baud.max(1)), 3)
    };
    if baud != 921_600 {
        while faktor > 0xFFF0 && teiler > 0 {
            faktor >>= 3;
            teiler -= 1;
        }
        if faktor > 0xFFF0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("Baudrate {baud} nicht einstellbar")));
        }
        faktor = 0x10000 - faktor;
    }
    // Bit 7: sonst wartet der CH341A, bis der Puffer voll ist
    let teiler = teiler | 0x0080;
    aus(fd, AUS_HERSTELLER, 0x9A, 0x1312, ((faktor & 0xFF00) as u16) | teiler, &[])?;
    aus(fd, AUS_HERSTELLER, 0x9A, 0x0F2C, (faktor & 0xFF) as u16, &[])
}

fn ch34x(fd: i32, p: &PortParameter) -> io::Result<()> {
    let _ = ein(fd, 0x5F, 0, 0, 2);
    aus(fd, AUS_HERSTELLER, 0xA1, 0, 0, &[])?;
    ch34x_baud(fd, p.baud)?;
    let _ = ein(fd, 0x95, 0x2518, 0, 2);
    let datenbits: u16 = match p.datenbits {
        5 => 0,
        6 => 1,
        7 => 2,
        _ => 3,
    };
    let paritaet: u16 = match p.paritaet {
        Paritaet::Keine => 0,
        Paritaet::Ungerade => 0x08,
        Paritaet::Gerade => 0x18,
    };
    let stopp: u16 = if p.stoppbits == Stoppbits::Zwei { 0x04 } else { 0 };
    // Empfang und Senden ein, Zeichenformat
    aus(fd, AUS_HERSTELLER, 0x9A, 0x2518, 0x80 | 0x40 | datenbits | paritaet | stopp, &[])?;
    let _ = ein(fd, 0x95, 0x0706, 0, 2);
    aus(fd, AUS_HERSTELLER, 0xA1, 0x501F, 0xD90A, &[])?;
    ch34x_baud(fd, p.baud)?;
    let (dtr, rts) = leitungen(p);
    let bits = (if dtr { 0x20 } else { 0 }) | (if rts { 0x40 } else { 0 });
    aus(fd, AUS_HERSTELLER, 0xA4, !bits, 0, &[])
}

// ── Datenstrom ────────────────────────────────────────────────────────────────

/// Offene USB-Verbindung; wird geschlossen, wenn alle Zugriffe freigegeben sind.
struct Verbindung {
    conn: GlobalRef,
    ifaces: Vec<GlobalRef>,
    fd: i32,
    ep_ein: u8,
    ep_aus: u8,
    paket: usize,
    /// FTDI: jedes empfangene Paket beginnt mit zwei Statusbytes
    ftdi: bool,
}

impl Drop for Verbindung {
    fn drop(&mut self) {
        let conn = self.conn.as_obj();
        let _ = java(|env, _| {
            for iface in &self.ifaces {
                env.call_method(conn, "releaseInterface", "(Landroid/hardware/usb/UsbInterface;)Z", &[JValue::Object(iface.as_obj())])?;
            }
            env.call_method(conn, "close", "()V", &[])?;
            Ok(())
        });
    }
}

struct Port {
    verbindung: Arc<Verbindung>,
    puffer: Vec<u8>,
    pos: usize,
    len: usize,
    timeout: Duration,
}

impl Read for Port {
    fn read(&mut self, ziel: &mut [u8]) -> io::Result<usize> {
        let start = Instant::now();
        while self.pos == self.len {
            let rest = self.timeout.saturating_sub(start.elapsed());
            if rest.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            // genau ein Paket anfordern: bei Zeitüberschreitung geht so nichts verloren
            let groesse = self.puffer.len();
            let ms = rest.as_millis().clamp(1, u128::from(u32::MAX)) as u32;
            self.len = bulk(self.verbindung.fd, self.verbindung.ep_ein, self.puffer.as_mut_ptr(), groesse, ms)?;
            self.pos = if self.verbindung.ftdi { self.len.min(2) } else { 0 };
        }
        let n = (self.len - self.pos).min(ziel.len());
        ziel[..n].copy_from_slice(&self.puffer[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

impl Write for Port {
    fn write(&mut self, daten: &[u8]) -> io::Result<usize> {
        let n = daten.len().min(SCHREIB_BLOCK);
        // der Linux-Kernel liest bei OUT-Übertragungen nur aus dem Puffer
        bulk(self.verbindung.fd, self.verbindung.ep_aus, daten.as_ptr().cast_mut(), n, SCHREIB_TIMEOUT_MS)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl SeriellerPort for Port {
    fn setze_timeout(&mut self, timeout: Duration) {
        self.timeout = timeout;
    }

    fn leere_puffer(&mut self) {
        let alt = std::mem::replace(&mut self.timeout, Duration::from_millis(5));
        let mut rest = [0u8; 512];
        // höchstens einige Pakete verwerfen
        for _ in 0..32 {
            if self.read(&mut rest).is_err() {
                break;
            }
        }
        self.timeout = alt;
        self.pos = self.len;
    }

    fn klonen(&self) -> io::Result<Box<dyn SeriellerPort>> {
        let paket = self.verbindung.paket;
        Ok(Box::new(Port { verbindung: Arc::clone(&self.verbindung), puffer: vec![0; paket], pos: 0, len: 0, timeout: self.timeout }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ftdi_teiler_wie_linux_treiber() {
        // 9600 Bd: 3 MHz / 9600 = 312,5 → Teiler 312, Bruchteil 1/2
        assert_eq!(ftdi_teiler(9600).unwrap(), (312 | 0x4000, 0));
        // 115200 Bd: 26,04 → 26
        assert_eq!(ftdi_teiler(115_200).unwrap(), (26, 0));
        assert_eq!(ftdi_teiler(3_000_000).unwrap(), (0, 0));
    }
}
