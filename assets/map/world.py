"""Make assets/map/world.bin, the world map of a base's map view, from Natural Earth's
1:50m countries and populated places (public domain, naturalearthdata.com), in GeoJSON:

    python3 assets/map/world.py ne_50m_admin_0_countries.geojson \
        ne_50m_populated_places_simple.geojson assets/map/world.bin

The format (little-endian), read by `pyrite_ui::map::World`:
    b"PYMAP1\n"
    u16 countries, each:
        u8 names, each: 2 bytes of language (ASCII: "en", "fr"…, "zt" for traditional
            Chinese), u8 length, UTF-8 bytes
        i16 longitude, i16 latitude of its label (hundredths of a degree)
        u8 the zoom from which its label shows
        u16 rings, each: u16 points, each: i16 longitude, i16 latitude (hundredths)
    u16 places, each:
        u8 length, UTF-8 name; i16 longitude, i16 latitude; u8 its rank (0: the largest)
"""
import json
import struct
import sys

LANGS = ["en", "ar", "de", "el", "es", "fr", "he", "hu", "id", "it", "ja", "ko", "nl", "pl",
         "pt", "ru", "sv", "tr", "uk", "vi", "zh", "zt"]


def deg(v):
    return max(-32767, min(32767, round(v * 100)))


def name(b):
    raw = b.encode("utf-8")[:255]
    return bytes([len(raw)]) + raw


def main(countries, places, out):
    data = bytearray(b"PYMAP1\n")
    feats = json.load(open(countries, encoding="utf-8"))["features"]
    data += struct.pack("<H", len(feats))
    for f in feats:
        p = f["properties"]
        names = []
        for lang in LANGS:
            key = "NAME_ZHT" if lang == "zt" else "NAME_" + lang.upper()
            value = p.get(key) or (p.get("NAME") if lang == "en" else None)
            if value and (lang == "en" or value != p.get("NAME_EN")):
                names.append((lang, value))
        data += bytes([len(names)])
        for lang, value in names:
            data += lang.encode("ascii") + name(value)
        data += struct.pack("<hhB", deg(p.get("LABEL_X") or 0), deg(p.get("LABEL_Y") or 0),
                            int(p.get("MIN_LABEL") or 5))
        g = f["geometry"]
        polys = g["coordinates"] if g["type"] == "MultiPolygon" else [g["coordinates"]]
        rings = [r for poly in polys for r in poly]
        data += struct.pack("<H", len(rings))
        for r in rings:
            data += struct.pack("<H", len(r))
            for lon, lat in r:
                data += struct.pack("<hh", deg(lon), deg(lat))
    feats = json.load(open(places, encoding="utf-8"))["features"]
    feats.sort(key=lambda f: f["properties"]["scalerank"])
    data += struct.pack("<H", len(feats))
    for f in feats:
        p = f["properties"]
        data += name(p["name"]) + struct.pack("<hhB", deg(p["longitude"]), deg(p["latitude"]),
                                             int(p["scalerank"]))
    open(out, "wb").write(data)


if __name__ == "__main__":
    main(*sys.argv[1:4])
