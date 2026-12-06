// Zweck:    Bluetooth-SPP unter Android: gekoppelte Geräte auflisten, RFCOMM-Verbindung öffnen, lesen und schreiben.
//           Gelesen wird nur, was anliegt (`available`), damit Zeitüberschreitung und Beenden möglich bleiben.
// Hardware: Tachymeter (Leica, Sokkia, Topcon) und GNSS-Empfänger mit Bluetooth-SPP
// Autor:    Johann Gerner

use super::{BT_PRAEFIX, java, java_fehler, sammlung, sdk_version, string, system_dienst};
use crate::plattform::{PortInfo, SeriellerPort};
use jni::JNIEnv;
use jni::objects::{GlobalRef, JObject, JValue};
use std::io::{self, Read, Write};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Serial Port Profile (SPP)
const SPP_UUID: &str = "00001101-0000-1000-8000-00805F9B34FB";
/// Abfrageintervall beim Warten auf Daten.
const ABFRAGE: Duration = Duration::from_millis(10);
/// Größter Block je Lesevorgang.
const BLOCK: usize = 4096;
/// Android 12: Bluetooth-Berechtigung zur Laufzeit
const SDK_S: i32 = 31;
const ERLAUBT: i32 = 0;

fn adapter<'l>(env: &mut JNIEnv<'l>, act: &JObject) -> jni::errors::Result<Option<JObject<'l>>> {
    let dienst = system_dienst(env, act, "bluetooth")?;
    if dienst.is_null() {
        return Ok(None);
    }
    let adapter = env.call_method(&dienst, "getAdapter", "()Landroid/bluetooth/BluetoothAdapter;", &[])?.l()?;
    Ok((!adapter.is_null()).then_some(adapter))
}

/// Prüft die Bluetooth-Berechtigung (ab Android 12) und fragt sie bei Bedarf an.
fn berechtigung(env: &mut JNIEnv, act: &JObject, anfragen: bool) -> jni::errors::Result<bool> {
    if sdk_version(env)? < SDK_S {
        return Ok(true);
    }
    let recht = env.new_string("android.permission.BLUETOOTH_CONNECT")?;
    let erlaubt = env.call_method(act, "checkSelfPermission", "(Ljava/lang/String;)I", &[JValue::Object(&recht)])?.i()? == ERLAUBT;
    if !erlaubt && anfragen {
        let liste = env.new_object_array(1, "java/lang/String", &recht)?;
        env.call_method(act, "requestPermissions", "([Ljava/lang/String;I)V", &[JValue::Object(&liste), JValue::Int(1)])?;
    }
    Ok(erlaubt)
}

/// Gekoppelte Geräte; `Err` mit Hinweis, wenn Bluetooth fehlt, aus ist oder die Berechtigung fehlt.
pub(super) fn liste(env: &mut JNIEnv, act: &JObject, anfragen: bool) -> jni::errors::Result<Result<Vec<PortInfo>, String>> {
    let Some(adapter) = adapter(env, act)? else {
        return Ok(Err("Kein Bluetooth vorhanden.".into()));
    };
    if !berechtigung(env, act, anfragen)? {
        return Ok(Err("Bluetooth: Berechtigung „Geräte in der Nähe“ fehlt – „Aktualisieren“ tippen und erlauben.".into()));
    }
    if !env.call_method(&adapter, "isEnabled", "()Z", &[])?.z()? {
        return Ok(Err("Bluetooth ist ausgeschaltet.".into()));
    }
    let geraete = env.call_method(&adapter, "getBondedDevices", "()Ljava/util/Set;", &[])?.l()?;
    let mut ports = Vec::new();
    for geraet in sammlung(env, &geraete)? {
        let name = string(env, &geraet, "getName")?;
        let adresse = string(env, &geraet, "getAddress")?;
        ports.push(PortInfo { name: format!("{BT_PRAEFIX}{adresse}"), beschreibung: format!("Bluetooth {name}") });
    }
    ports.sort_by(|a, b| a.beschreibung.cmp(&b.beschreibung));
    Ok(Ok(ports))
}

struct Verbindung {
    socket: GlobalRef,
    eingang: GlobalRef,
    ausgang: GlobalRef,
}

impl Drop for Verbindung {
    fn drop(&mut self) {
        let _ = java(|env, _| env.call_method(self.socket.as_obj(), "close", "()V", &[]).map(|_| ()));
    }
}

/// Baut die RFCOMM-Verbindung auf (erst gesichert, dann ungesichert – manche SPP-Module verlangen das).
pub(super) fn oeffne(adresse: &str, timeout: Duration) -> Result<Box<dyn SeriellerPort>, String> {
    let verbindung = java(|env, act| verbinde(env, act, adresse)).map_err(|e| format!("Bluetooth: {e:#}"))??;
    Ok(Box::new(Port { verbindung: Arc::new(verbindung), timeout }))
}

fn verbinde(env: &mut JNIEnv, act: &JObject, adresse: &str) -> jni::errors::Result<Result<Verbindung, String>> {
    let Some(adapter) = adapter(env, act)? else {
        return Ok(Err("Kein Bluetooth vorhanden".into()));
    };
    if !berechtigung(env, act, true)? {
        return Ok(Err("Bluetooth-Berechtigung bitte im Android-Dialog erlauben und dann erneut verbinden.".into()));
    }
    let adresse = env.new_string(adresse)?;
    let geraet = env
        .call_method(&adapter, "getRemoteDevice", "(Ljava/lang/String;)Landroid/bluetooth/BluetoothDevice;", &[JValue::Object(&adresse)])?
        .l()?;
    // laufende Gerätesuche bremst den Verbindungsaufbau
    let _ = env.call_method(&adapter, "cancelDiscovery", "()Z", &[]);
    let _ = java_fehler(env);
    let uuid_text = env.new_string(SPP_UUID)?;
    let uuid = env.call_static_method("java/util/UUID", "fromString", "(Ljava/lang/String;)Ljava/util/UUID;", &[JValue::Object(&uuid_text)])?.l()?;
    let mut letzter_fehler = String::new();
    // 1. gesichert über SDP, 2. ungesichert über SDP, 3. direkt Kanal 1 (verborgene API): viele ältere
    //    SPP-Module in Tachymetern melden den SPP-Dienst nicht korrekt per SDP und sind nur so erreichbar.
    let versuche = [
        ("createRfcommSocketToServiceRecord", "(Ljava/util/UUID;)Landroid/bluetooth/BluetoothSocket;", JValue::Object(&uuid)),
        ("createInsecureRfcommSocketToServiceRecord", "(Ljava/util/UUID;)Landroid/bluetooth/BluetoothSocket;", JValue::Object(&uuid)),
        ("createRfcommSocket", "(I)Landroid/bluetooth/BluetoothSocket;", JValue::Int(1)),
    ];
    for (methode, signatur, argument) in versuche {
        let socket = match env.call_method(&geraet, methode, signatur, &[argument]).and_then(|s| s.l()) {
            Ok(s) if !s.is_null() => s,
            _ => {
                let f = java_fehler(env).unwrap_or_else(|| "kein Socket".into());
                log::warn!("Bluetooth {methode}: {f}");
                continue;
            }
        };
        if env.call_method(&socket, "connect", "()V", &[]).is_ok() {
            log::info!("Bluetooth verbunden über {methode}");
            let eingang = env.call_method(&socket, "getInputStream", "()Ljava/io/InputStream;", &[])?.l()?;
            let ausgang = env.call_method(&socket, "getOutputStream", "()Ljava/io/OutputStream;", &[])?.l()?;
            return Ok(Ok(Verbindung {
                socket: env.new_global_ref(&socket)?,
                eingang: env.new_global_ref(&eingang)?,
                ausgang: env.new_global_ref(&ausgang)?,
            }));
        }
        letzter_fehler = java_fehler(env).unwrap_or_default();
        log::warn!("Bluetooth {methode}: {letzter_fehler}");
        let _ = env.call_method(&socket, "close", "()V", &[]);
        let _ = java_fehler(env);
        // dem Stack Zeit geben, den abgebrochenen Kanal freizugeben
        std::thread::sleep(Duration::from_millis(300));
    }
    Ok(Err(format!("Bluetooth-Verbindung fehlgeschlagen. Ist das Gerät eingeschaltet und in Reichweite? ({letzter_fehler})")))
}

fn abgebrochen(e: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::BrokenPipe, e.to_string())
}

struct Port {
    verbindung: Arc<Verbindung>,
    timeout: Duration,
}

impl Port {
    /// Liest, was anliegt: `None` = nichts da, `Some(None)` = Verbindung beendet.
    fn lies_vorhandenes(&self, max: usize) -> io::Result<Option<Option<Vec<i8>>>> {
        let eingang = self.verbindung.eingang.as_obj();
        java(|env, _| {
            let anzahl = env.call_method(eingang, "available", "()I", &[])?.i()?;
            if anzahl <= 0 {
                return Ok(None);
            }
            let n = (anzahl as usize).min(max) as i32;
            let feld = env.new_byte_array(n)?;
            let gelesen = env.call_method(eingang, "read", "([BII)I", &[JValue::Object(&feld), JValue::Int(0), JValue::Int(n)])?.i()?;
            if gelesen < 0 {
                return Ok(Some(None));
            }
            let mut daten = vec![0i8; gelesen as usize];
            env.get_byte_array_region(&feld, 0, &mut daten)?;
            Ok(Some(Some(daten)))
        })
        .map_err(abgebrochen)
    }
}

impl Read for Port {
    fn read(&mut self, puffer: &mut [u8]) -> io::Result<usize> {
        let start = Instant::now();
        loop {
            match self.lies_vorhandenes(puffer.len().min(BLOCK))? {
                Some(Some(daten)) => {
                    for (z, q) in puffer.iter_mut().zip(&daten) {
                        *z = *q as u8;
                    }
                    return Ok(daten.len());
                }
                Some(None) => return Err(abgebrochen("Bluetooth-Verbindung beendet")),
                None if start.elapsed() >= self.timeout => return Err(io::ErrorKind::TimedOut.into()),
                None => std::thread::sleep(ABFRAGE),
            }
        }
    }
}

impl Write for Port {
    fn write(&mut self, daten: &[u8]) -> io::Result<usize> {
        let ausgang = self.verbindung.ausgang.as_obj();
        java(|env, _| {
            let feld = env.byte_array_from_slice(daten)?;
            env.call_method(ausgang, "write", "([B)V", &[JValue::Object(&feld)])?;
            Ok(())
        })
        .map_err(abgebrochen)?;
        Ok(daten.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        let ausgang = self.verbindung.ausgang.as_obj();
        java(|env, _| env.call_method(ausgang, "flush", "()V", &[]).map(|_| ())).map_err(abgebrochen)
    }
}

impl SeriellerPort for Port {
    fn setze_timeout(&mut self, timeout: Duration) {
        self.timeout = timeout;
    }

    fn leere_puffer(&mut self) {
        while let Ok(Some(Some(_))) = self.lies_vorhandenes(BLOCK) {}
    }

    fn klonen(&self) -> io::Result<Box<dyn SeriellerPort>> {
        Ok(Box::new(Port { verbindung: Arc::clone(&self.verbindung), timeout: self.timeout }))
    }
}
