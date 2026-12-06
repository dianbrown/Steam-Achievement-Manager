import argparse
import json
import shutil
import sys
from pathlib import Path

ART = ("library_hero.jpg", "logo.png", "header.jpg", "library_600x900.jpg")

GAMES = [
    (431730, "Aseprite"),
    (2379780, "Balatro"),
    (2835570, "Buckshot Roulette"),
    (3950130, "Database Detective: Minor Crimes Division"),
    (311690, "Enter the Gungeon"),
    (2142790, "Fields of Mistria"),
    (1700270, "Lucky Tower Ultimate"),
    (4704690, "MECCHA CHAMELEON"),
    (3405340, "Megabonk"),
    (606150, "Moonlighter"),
    (413150, "Stardew Valley"),
    (673750, "Super Bunny Man"),
    (105600, "Terraria"),
    (1281930, "tModLoader"),
    (431960, "Wallpaper Engine"),
]

STARDEW = 413150

ACHIEVEMENTS = [
    ("Achievement_00", "Greenhorn", "Earn 15,000g", True, False),
    ("Achievement_01", "Cowpoke", "Earn 50,000g", True, False),
    ("Achievement_02", "Homesteader", "Earn 250,000g", True, False),
    ("Achievement_03", "Millionaire", "Earn 1,000,000g", True, False),
    ("Achievement_04", "Legend", "Earn 10,000,000g", False, False),
    ("Achievement_33", "Prairie King", "Beat Journey Of The Prairie King.", False, True),
    ("Achievement_05", "A Complete Collection", "Complete the museum collection.", False, False),
    ("Achievement_06", "A New Friend", "Reach a 5-heart friend level with someone.", True, False),
    ("Achievement_07", "Best Friends", "Reach a 10-heart friend level with someone.", True, False),
    ("Achievement_08", "The Beloved Farmer", "Reach a 10-heart friend level with 8 people.", False, False),
    ("Achievement_09", "Cliques", "Reach a 5-heart friend level with 4 people.", True, False),
    ("Achievement_10", "Networking", "Reach a 5-heart friend level with 10 people.", True, False),
    ("Achievement_11", "Popular", "Reach a 5-heart friend level with 20 people.", False, False),
    ("Achievement_12", "Cook", "Cook 10 different recipes.", True, False),
    ("Achievement_13", "Sous Chef", "Cook 25 different recipes.", True, False),
    ("Achievement_14", "Gourmet Chef", "Cook every recipe.", False, False),
    ("Achievement_15", "Moving Up", "Upgrade your house.", True, False),
    ("Achievement_16", "Living Large", "Upgrade your house to the maximum size.", False, False),
    ("Achievement_17", "D.I.Y.", "Craft 15 different items.", True, False),
    ("Achievement_18", "Artisan", "Craft 30 different items.", True, False),
    ("Achievement_19", "Craft Master", "Craft every item.", False, False),
    ("Achievement_20", "Fisherman", "Catch 10 different fish.", True, False),
    ("Achievement_21", "Ol' Mariner", "Catch 24 different fish.", True, False),
    ("Achievement_22", "Master Angler", "Catch every fish.", False, False),
    ("Achievement_23", "Mother Catch", "Catch 100 fish.", True, False),
    ("Achievement_24", "Treasure Trove", "Donate 40 different items to the museum.", False, False),
    ("Achievement_25", "Gofer", "Complete 10 Help Wanted requests.", True, False),
    ("Achievement_26", "A Big Help", "Complete 40 Help Wanted requests.", False, False),
    ("Achievement_27", "Polyculture", "Ship 15 of each crop.", False, False),
    ("Achievement_28", "Monoculture", "Ship 300 of one crop.", True, False),
    ("Achievement_29", "Full Shipment", "Ship every item.", False, False),
    ("Achievement_30", "The Bottom", "Reach the lowest level of the mines.", True, False),
    ("Achievement_31", "Local Legend", "Restore the Pelican Town Community Center.", False, False),
    ("Achievement_32", "Mystery Of The Stardrops", "Find every stardrop.", False, False),
    ("Achievement_34", "Fector's Challenge", "Beat Journey Of The Prairie King without dying.", False, True),
    ("Achievement_35", "Full House", "Get married and have two kids.", False, False),
    ("Achievement_36", "Singular Talent", "Reach level 10 in a skill.", True, False),
    ("Achievement_37", "Master Of The Five Ways", "Reach level 10 in every skill.", False, False),
    ("Achievement_38", "Protector Of The Valley", "Complete all of the Monster Slayer goals.", False, False),
]

STATISTICS = [
    ("stat_days_played", "Days played", "Integer", 412),
    ("stat_gold_earned", "Gold earned", "Integer", 1284512),
    ("stat_fish_caught", "Fish caught", "Integer", 236),
    ("stat_items_crafted", "Items crafted", "Integer", 1180),
    ("stat_mine_level", "Deepest mine level", "Integer", 120),
    ("stat_steps_taken", "Steps taken", "Integer", 893420),
    ("stat_daily_luck", "Average daily luck", "Float", 0.035),
]


def player() -> dict:
    entries = [
        {
            "key": key,
            "name": name,
            "description": description,
            "protected": protected,
            "value": {"Achievement": unlocked},
        }
        for key, name, description, unlocked, protected in ACHIEVEMENTS
    ]
    entries += [
        {"key": key, "name": name, "description": "", "protected": False, "value": {kind: value}}
        for key, name, kind, value in STATISTICS
    ]
    return {"account": 76561190000000001, "entries": entries}


def fixture() -> dict:
    return {
        "games": [{"id": app, "name": name} for app, name in GAMES],
        "players": {str(STARDEW): player()},
    }


def copy_art(steam: Path, out: Path) -> list[int]:
    missing = []
    source_cache = steam / "appcache" / "librarycache"
    target_cache = out / "appcache" / "librarycache"
    for app, _ in GAMES:
        found = False
        for name in ART:
            candidates = [source_cache / str(app) / name, source_cache / f"{app}_{name}"]
            candidates += sorted((source_cache / str(app)).glob(f"*/{name}"))
            source = next((path for path in candidates if path.is_file()), None)
            if source is None:
                continue
            target = target_cache / str(app) / name
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source, target)
            found = True
        if not found:
            missing.append(app)
    return missing


def self_test() -> None:
    data = fixture()
    entries = data["players"][str(STARDEW)]["entries"]
    assert len(entries) == len(ACHIEVEMENTS) + len(STATISTICS)
    assert len({entry["key"] for entry in entries}) == len(entries)
    assert any(entry["protected"] for entry in entries)
    assert {game["id"] for game in data["games"]} >= {STARDEW}
    json.dumps(data)
    print("preview fixture self-test passed")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--steam", type=Path)
    parser.add_argument("--out", type=Path)
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        self_test()
        return 0
    if args.steam is None or args.out is None:
        parser.error("--steam and --out are required")
    args.out.mkdir(parents=True, exist_ok=True)
    (args.out / "fixture.json").write_text(json.dumps(fixture(), indent=1), encoding="utf-8")
    missing = copy_art(args.steam, args.out)
    print(f"wrote {args.out} with {len(GAMES)} games; no cached art for {missing or 'none'}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
