#!/usr/bin/env python3
"""Convierte el ZIP exportado por Globbie en datos de prueba sin datos personales.

Uso: python3 -I tools/redact_capture.py <export.zip> <carpeta_destino> <serial_falso>

- getprop: solo se guardan propiedades de producto, compilación, SoC y CSC (lista
  cerrada); el resto (serial, IMEI, Wi-Fi, Bluetooth, cuentas...) se descarta.
- settings list: solo una lista cerrada de claves de instalación, teclado y
  depuración; el resto se descarta (android_id, nombre del móvil, redes...).
- Las apps de terceros se renombran a com.example.userappNNN en todas las
  salidas, salvo las de una lista pública (Google, Samsung, Microsoft...), las
  preinstaladas de fábrica (`/data/preload/`), las del catálogo de apps de los
  perfiles y unos pocos navegadores conocidos (sirven para la regla del navegador).
- Las rutas /data/app/~~xxx==/pkg-yyy==/ se normalizan.
- No guarda `dumpsys package` (las pruebas generan una salida mínima).
"""
import json
import re
import sys
import zipfile

PROP_KEEP = re.compile(
    r"^(ro\.product\.(brand|model|manufacturer|device|name|cpu\.abi|cpu\.abilist|first_api_level)"
    r"|ro\.product\.(system|vendor|odm)\.(brand|model|manufacturer|device|name)"
    r"|ro\.build\.(version\.[a-z_]+|display\.id|id|type|tags|characteristics|flavor|product)"
    r"|ro\.build\.version\.oneui"
    r"|ro\.soc\.(manufacturer|model)|ro\.hardware|ro\.board\.platform|ro\.chipname"
    r"|ro\.csc\.(sales_code|country_code|countryiso_code)"
    r"|ro\.vivo\.[a-z_.]+|ro\.vendor\.build\.(version\.[a-z_]+|display\.id)"
    r"|ro\.system\.build\.version\.[a-z_]+)$"
)
# Aunque encajen arriba, nunca se guardan identificadores del aparato (eSIM, IMEI...).
PROP_DROP = re.compile(r"(eid|imei|meid|iccid|serial|uuid|(^|\.)sn($|\.)|mac(addr)?$|wifi|bt\.|bluetooth)", re.I)
SETTINGS_KEEP = {
    "default_input_method", "enabled_input_methods", "selected_input_method_subtype",
    "package_verifier_enable", "package_verifier_user_consent", "verifier_verify_adb_installs",
    "adb_enabled", "development_settings_enabled", "install_non_market_apps",
    "auto_time", "auto_time_zone", "screen_off_timeout", "font_scale",
    "low_power", "airplane_mode_on", "wifi_on", "bluetooth_on",
}
KNOWN_BROWSERS = {"io.github.forkmaintainers.iceraven", "org.mozilla.firefox", "org.mozilla.fennec_fdroid"}
PUBLIC_PREFIXES = ("com.google.", "com.android.", "com.samsung.", "com.sec.", "android",
                   "com.microsoft.", "com.facebook.", "com.vivo.", "com.bbk.", "com.iqoo.")

FILES = {
    "getprop": "getprop.txt", "pm list packages": "pm_list_all.txt",
    "pm list packages -s": "pm_list_s.txt", "pm list packages -d": "pm_list_d.txt",
    "pm list packages -3": "pm_list_3.txt", "pm list packages -u": "pm_list_u.txt",
    "pm list packages -f": "pm_list_f.txt", "ime list -s": "ime_list.txt",
    "settings list global": "settings_list_global.txt",
    "settings list secure": "settings_list_secure.txt",
    "settings list system": "settings_list_system.txt",
    "dumpsys deviceidle whitelist": "deviceidle.txt", "logcat -d -b crash": "logcat_crash.txt",
}


def catalog_packages():
    """Paquetes que nombra algún apps_catalog.json de los perfiles (son públicos)."""
    import os
    root = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "profiles")
    found = set()

    def walk(x):
        if isinstance(x, dict):
            for k, v in x.items():
                if k in ("package", "secondary_package") and isinstance(v, str):
                    found.add(v)
                else:
                    walk(v)
        elif isinstance(x, list):
            for i in x:
                walk(i)

    for d in sorted(os.listdir(root)):
        f = os.path.join(root, d, "apps_catalog.json")
        if os.path.isfile(f):
            walk(json.load(open(f, encoding="utf-8")))
    return found


def main(src, dst, fake_serial):
    with zipfile.ZipFile(src) as z:
        lines = z.read("commands.jsonl").decode("utf-8").splitlines()
    outs = {}
    serial = None
    for line in lines:
        r = json.loads(line)
        args = r["args"]
        if args[:1] == ["-s"] and args[2:3] == ["shell"]:
            serial = args[1]
            outs[" ".join(args[3:])] = r["stdout"]

    third = [l[8:].strip() for l in outs["pm list packages -3"].splitlines() if l.startswith("package:")]
    preload = set(re.findall(r"^package:/data/preload/\S*=([\w.]+)\s*$", outs.get("pm list packages -f", ""), re.M))
    keep = preload | catalog_packages() | KNOWN_BROWSERS
    rename = {}
    for p in sorted(third):
        if not p.startswith(PUBLIC_PREFIXES) and p not in keep:
            rename[p] = f"com.example.userapp{len(rename) + 1:03d}"
    pat = re.compile(r"(?<![\w.])(" + "|".join(map(re.escape, sorted(rename, key=len, reverse=True))) + r")(?![\w])") if rename else None

    def clean(text):
        text = re.sub(r"/data/app/~~[^/]+/([\w.]+)-[^/]+/", r"/data/app/~~x==/\1-x==/", text)
        if pat:
            text = pat.sub(lambda m: rename[m.group(1)], text)
        if serial:
            text = text.replace(serial, fake_serial)
        return text

    def keep_props(text):
        keep = [l for l in text.splitlines() if (m := re.match(r"^\[([^\]]+)\]", l)) and PROP_KEEP.match(m.group(1)) and not PROP_DROP.search(m.group(1))]
        return "\n".join(keep) + "\n"

    def keep_settings(text):
        keep = [l for l in text.splitlines() if l.split("=", 1)[0] in SETTINGS_KEEP]
        return "\n".join(keep) + "\n"

    import os
    os.makedirs(dst, exist_ok=True)
    for cmd, name in FILES.items():
        text = outs.get(cmd, "")
        if cmd == "getprop":
            text = keep_props(text)
        elif cmd.startswith("settings list"):
            text = keep_settings(text)
        open(os.path.join(dst, name), "w", encoding="utf-8").write(clean(text))
    for cmd, text in outs.items():
        if cmd.startswith("settings get "):
            _, _, ns, key = cmd.split()
            open(os.path.join(dst, f"settings_{ns}_{key}.txt"), "w", encoding="utf-8").write(clean(text))
        elif cmd.startswith("pm path "):
            open(os.path.join(dst, f"pm_path_{cmd[8:]}.txt"), "w", encoding="utf-8").write(clean(text))
    print(f"{len(rename)} apps de terceros renombradas; serial sustituido: {serial is not None}")


if __name__ == "__main__":
    main(*sys.argv[1:4])
