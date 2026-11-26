"""Build local PlayStation game indexes from DAT and GameTDB files."""
import json
import re
from collections import Counter, defaultdict
from pathlib import Path
from xml.etree import ElementTree

DATABASE = Path(__file__).resolve().parents[1] / "Database"
PLATFORM = re.compile(r"^Sony - (PlayStation(?: [234]| Portable| Vita)?)(?= |$)")
CONTENT_ID = re.compile(r"[A-Z]{2}[0-9]{4}-([A-Z]{4}[0-9]{5})_[A-Z0-9_-]+")
SERIAL = re.compile(r"[A-Z]{4}-?[0-9]{5}")
MEDIA = {".bin", ".iso", ".img", ".pkg", ".chd", ".pbp", ".vpk", ".psv"}


def save(name, data):
    path = DATABASE / name
    staged = path.with_suffix(".json.tmp")
    staged.write_text(json.dumps(data, ensure_ascii=False, separators=(",", ":"),
                                 sort_keys=True) + "\n", encoding="utf-8")
    staged.replace(path)


def main():
    hash_path = DATABASE / "game-titles.json"
    hashes = json.loads(hash_path.read_text(encoding="utf-8")) if hash_path.exists() else {}
    ids = defaultdict(dict)
    aliases = defaultdict(set)
    for path in sorted(DATABASE.rglob("*.dat")):
        match = PLATFORM.match(path.name)
        if not match or "BIOS Datfile" in path.name or "Development Kit Hard Drives" in path.name:
            continue
        platform = match[1]
        provider = "No-Intro" if " (" in path.name and " - Datfile" not in path.name else "Redump"
        for game in ElementTree.parse(path).getroot().findall("game"):
            title = game.findtext("description") or game.get("name")
            if not title or title.startswith("[BIOS]"):
                continue
            primary = not any(f"({kind})" in path.name for kind in
                              ("Avatars", "DLC", "Themes", "Updates", "SingStore"))
            for rom in game.findall("rom"):
                filename = rom.get("name", "")
                digest = rom.get("sha1", "")
                size = rom.get("size", "")
                if (Path(filename).suffix.lower() in MEDIA and size.isascii() and size.isdecimal()
                        and re.fullmatch(r"[0-9a-fA-F]{40}", digest)):
                    hashes.setdefault(f"{int(size)}:{digest.lower()}",
                                      {"name": title, "console": platform, "source": provider})
            identifiers = [game.findtext("game_id", "")]
            identifiers.extend(rom.get("serial", "") for rom in game.findall("rom"))
            for identifier in identifiers:
                identifier = identifier.upper().strip()
                content = CONTENT_ID.fullmatch(identifier)
                if content:
                    # Keep exact package IDs. Only base games contribute short aliases.
                    ids[platform].setdefault(identifier, title)
                    if primary:
                        aliases[platform, content[1]].add(title)
                elif primary and SERIAL.fullmatch(identifier):
                    aliases[platform, identifier.replace("-", "")].add(title)

    for (platform, serial), titles in aliases.items():
        if len(titles) == 1:
            ids[platform][serial] = next(iter(titles))
    ps2 = DATABASE / "ps2-serial-titles.json"
    if ps2.exists():
        ids["PlayStation 2"].update({serial.replace("-", ""): title for serial, title in
                                    json.loads(ps2.read_text(encoding="utf-8")).items()})
    gametdb = {}
    for path in sorted(DATABASE.rglob("ps3tdb*.xml")):
        for game in ElementTree.parse(path).getroot().findall("game"):
            serial = game.findtext("id", "").upper().strip()
            title = game.findtext("locale[@lang='EN']/title") or game.get("name")
            if serial and title:
                gametdb.setdefault(serial, title)
    ids["PlayStation 3"].update(gametdb)
    save("game-titles.json", hashes)
    save("game-ids.json", ids)
    print("SHA-1 records:", dict(sorted(Counter(v["console"] for v in hashes.values()).items())))
    print("Game IDs:", {platform: len(records) for platform, records in sorted(ids.items())})


if __name__ == "__main__":
    main()
