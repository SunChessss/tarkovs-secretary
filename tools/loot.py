"""Write data/loot.json, the loose loot points per map, from a saved https://json.tarkov.dev/regular/maps.

Usage: python tools/loot.py TARKOV_DEV_MAPS_JSON [TARKOV_DEV_MAPS_RU_JSON]
With the Russian names file it also writes data/containers.json: loot containers per map, by name.
Points are kept for every item the catalogue refers to: quest and hideout needs, keys, craft and barter results.
"""
import json, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def read(name):
    return json.loads((ROOT / 'data' / f'{name}.json').read_text(encoding='utf-8'))


def main(source, names=None):
    upstream = json.loads(Path(source).read_text(encoding='utf-8'))['data']['maps']
    maps = read('maps')
    wanted = set(read('ways'))
    for task in read('tasks') + read('hideout'):
        wanted.update(task.get('keys', []))
        for need in task['a']:
            wanted.update(need[0])
    for info in maps.values():
        wanted.update(lock[0] for lock in info['locks'])
    out, items, points = {}, set(), 0
    for map_id in maps:
        if map_id not in upstream:
            continue
        loot = {}
        for spot in upstream[map_id]['lootLoose']:
            p = spot['position']
            place = [round(p['x'], 1), round(p['z'], 1), round(p['y'], 1)]
            for item in spot['items']:
                if item in wanted and place not in loot.setdefault(item, []):
                    loot[item].append(place)
        out[map_id] = loot
        items.update(loot)
        points += sum(len(v) for v in loot.values())
    (ROOT / 'data' / 'loot.json').write_text(json.dumps(out, separators=(',', ':')), encoding='utf-8')
    print(f'Loot: {len(items)} items, {points} points')
    if names:
        whole = json.loads(Path(source).read_text(encoding='utf-8'))['data']
        ru = json.loads(Path(names).read_text(encoding='utf-8'))
        ru = ru.get('data', ru)
        kinds = {key: ru.get(kind['name'], kind['name']) for key, kind in whole['lootContainers'].items()}
        boxes, count = {}, 0
        for map_id in maps:
            found = {}
            for box in upstream.get(map_id, {}).get('lootContainers', []):
                p = box['position']
                found.setdefault(kinds[box['lootContainer']], []).append([round(p['x'], 1), round(p['z'], 1), round(p['y'], 1)])
            boxes[map_id] = found
            count += sum(len(v) for v in found.values())
        (ROOT / 'data' / 'containers.json').write_text(json.dumps(boxes, ensure_ascii=False, separators=(',', ':')), encoding='utf-8')
        print(f'Containers: {count} on {sum(bool(v) for v in boxes.values())} maps')


if __name__ == '__main__':
    main(sys.argv[1], sys.argv[2] if len(sys.argv) > 2 else None)
