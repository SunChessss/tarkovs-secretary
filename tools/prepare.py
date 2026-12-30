"""Prepare runtime data for the native build of Tarkov's Secretary. Python 3.10+, standard library only.

Reads the versioned snapshot in data/ and the hint texts in data/tips.json, then writes
assets/data/*.json and assets/icons/*.webp, which the native app loads at start.
With --pack DIR it writes the same JSON files into DIR as a data pack for users.
"""
from pathlib import Path
import base64
import csv
import json
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
ASSETS = ROOT / 'assets'
SNAPSHOT = '2026-12-29'
SCHEMA = 1
SAFE = re.compile(r'^[\w.-]+$')


def read(name):
    return json.loads((ROOT / 'data' / f'{name}.json').read_text(encoding='utf-8-sig'))


PHOTOS = ASSETS / 'photos'


def asset(name, folder='photos'):
    """Check that a picture exists. Quest photos are not kept in the repository, so they are
    checked only when the folder is there (it comes with a release archive)."""
    if not SAFE.match(name):
        raise FileNotFoundError(name)
    if folder == 'photos' and not PHOTOS.is_dir():
        return
    if not (ASSETS / folder / name).is_file():
        raise FileNotFoundError(f'{folder}/{name}')


def credits(tasks):
    """Write assets/photos/CREDITS.csv: where every photo came from. The app does not show it."""
    rows = {}
    for task in tasks:
        for shot in task['shots']:
            own = shot[0].startswith('brief-')
            source = (shot[2] if len(shot) > 2 and shot[2] else '') or ("Tarkov's Secretary" if own else 'Tarkov.Help')
            rows.setdefault(shot[0], source.replace('Снимок RAID', "Tarkov's Secretary"))
        rows.setdefault(task['art'], 'Tarkov.dev')
    with (PHOTOS / 'CREDITS.csv').open('w', encoding='utf-8-sig', newline='') as out:
        table = csv.writer(out, delimiter=';')
        table.writerow(['File', 'Source'])
        table.writerows(sorted(rows.items()))
    return len(rows)


def tips():
    """Walkthrough hints written for this project, by quest key."""
    return read('tips')


def validate(db):
    ids = set()
    for task in db['tasks'] + db['hideout']:
        assert task['id'] not in ids and re.match(r'^[\w-]+$', task['id']), task['id']
        ids.add(task['id'])
    for task in db['tasks']:
        assert task['shots'] and task['art'], task['n']
        asset(task['art'])
        for shot in task['shots']:
            asset(shot[0])
        for req, _ in task['req']:
            assert req in ids, req
        for _, _, points, _ in task['o']:
            for mid, pos in points:
                assert db['maps'][mid]['plan'] in db['plans'] and len(pos) == 3
    for name, plan in db['plans'].items():
        for layer in plan['layers']:
            if not plan['tile']:
                asset(layer[1], 'maps')
            else:
                for x in range(2 if name == 'icebreaker' else 8):
                    for y in range(8):
                        asset(f'{layer[1]}_{x}_{y}.png', 'maps')
    with (ROOT / 'data/photos-129.csv').open(encoding='utf-8-sig', newline='') as f:
        rows = list(csv.reader(f, delimiter=';'))[1:]
        assert len({r[1] for r in rows}) == 129
        for row in rows:
            assert row[1] in ids
            asset(row[3])


CONTAINER_NAMES = {
    'Труп Дикого': 'Труп дикого',
    'Большой зеленый оружейный ящик': 'Зеленый оружейный ящик',
    'Малый оружейный ящик': 'Оружейный кофр',
    'Плоский оружейный ящик': 'Большой оружейный кофр',
    'Большой черный оружейный ящик': 'Черный оружейный ящик',
    'Ящик с инструментами': 'Ящик для инструментов',
    'Ящик с инструментами (дерев.)': 'Ящик для инструментов',
    'Ящик технического снабжения': 'Ящик техснабжения',
    'Труп ЧВК': 'Труп бойца ЧВК',
    'Багажный чемодан': 'Пластиковый чемодан',
    'Схрон в земле': 'Закопанный ящик',
    'Ящик Медобеспечения': 'Ящик медобеспечения',
    'Медсумка СМУ06': 'Медсумка',
}


def requirements(tasks):
    """Add what tools/requirements.py collected: loyalty lines and the Kappa mark.

    The chain of previous quests stays as the game data has it: the site lists
    alternative branches and both faction variants there, which would lock quests wrongly.
    """
    file = ROOT / 'data/requirements.json'
    extra = json.loads(file.read_text(encoding='utf-8')) if file.is_file() else {}
    for task in tasks:
        info = extra.get(task['id'])
        task['reqs'] = info['lines'] if info else []
        task['kap'] = bool(task['kap'] or (info and info['kappa']))
    if extra:
        print(f"Requirements: {sum(bool(t['reqs']) for t in tasks)} quests with lines, Kappa {sum(t['kap'] for t in tasks)}")


def story(db):
    """Story chapters (tools/story_src.py): map names become ids, anchors become game coordinates."""
    source = ROOT / 'data/story.json'
    if not source.is_file():
        return []
    chapters = json.loads(source.read_text(encoding='utf-8'))
    by_name = {}
    for map_id, info in db['maps'].items():
        by_name.setdefault(info['n'], map_id)
    names = {name: item for item, name in db['items'].items()}
    ids = {c['id'] for c in chapters}
    for c in chapters:
        assert all(link in ids for link in c['prev'] + c['next']), c['id']
        c['items'] = [names[n] for n in c['items'] if n in names]
        for step in c['steps']:
            kind, _, what = step.pop('at').partition(':')
            map_id = by_name[step['map']] if step['map'] else ''
            step['map'] = map_id
            if not kind:
                continue
            info = db['maps'][map_id]
            if kind == 'lock':
                step['p'] = next(pos for key, pos in info['locks'] if key == what)
                step['exact'] = True
            elif kind == 'exit':
                step['p'] = next(pos for name, _, pos in info['ex'] if what in name)
            else:
                assert kind == 'label', kind
                x, z = next(pos for pos, name in db['plans'][info['plan']]['labels'] if name == what)
                step['p'] = [x, z, 0]
    return chapters


def load():
    db = {name: read(name) for name in ('tasks', 'hideout', 'items', 'traders', 'maps', 'plans', 'ways')}
    extents, labels = read('extents'), read('labels-ru')
    for key, plan in db['plans'].items():
        plan['cols'] = 2 if key == 'icebreaker' else 8
        plan['layers'] = [[name, file, extents.get(key, {}).get(name, [])] for name, file in plan['layers']]
        plan['labels'] = [[pos, labels.get(name, name)] for pos, name in plan['labels']]
    requirements(db['tasks'])
    # Fresh loose loot points (tools/loot.py) replace the ones that came with the maps.
    loot = ROOT / 'data/loot.json'
    if loot.is_file():
        for map_id, points in json.loads(loot.read_text(encoding='utf-8')).items():
            db['maps'][map_id]['loot'] = points
    sat = ROOT / 'data/satellite.json'
    for key, info in (json.loads(sat.read_text(encoding='utf-8')) if sat.is_file() else {}).items():
        for zoom, tiles in info['tiles'].items():
            for tile in tiles:
                if not (ASSETS / 'sat' / key / f'{zoom}_{tile}.jpg').is_file():
                    raise FileNotFoundError(f'sat/{key}/{zoom}_{tile}.jpg')
        db['plans'][key]['sat'] = {'frame': info['frame'], 'tiles': info['tiles']}
    boxes = ROOT / 'data/containers.json'
    boxes = json.loads(boxes.read_text(encoding='utf-8')) if boxes.is_file() else {}
    for map_id, info in db['maps'].items():
        info['boxes'] = boxes.get(map_id, {})
    finds = ROOT / 'data/finds.json'
    db['finds'] = json.loads(finds.read_text(encoding='utf-8')) if finds.is_file() else {}
    # The item pages name some containers differently from the game: bring them to the game's names.
    for info in db['finds'].values():
        info['containers'] = [[CONTAINER_NAMES.get(name, name), n] for name, n in info['containers']]
    db['story'] = story(db)
    db['tips'] = tips()
    db['meta'] = {'schema': SCHEMA, 'date': SNAPSHOT, 'tasks': len(db['tasks'])}
    validate(db)
    return db


def strip(db):
    """Leave no outside links or site names in what the app loads; sources live in NOTICE.md."""
    for task in db['tasks']:
        task.pop('wiki', None)
        task.pop('guide', None)
        task.pop('extra', None)
        task['shots'] = [shot[:2] for shot in task['shots']]
    return db


def icons():
    """Unpack the embedded WebP icons into files and return the list of keys."""
    folder = ASSETS / 'icons'
    folder.mkdir(exist_ok=True)
    keep = set()
    for key, uri in read('icons').items():
        assert SAFE.match(key), key
        head, body = uri.split(',', 1)
        assert head == 'data:image/webp;base64', key
        data = base64.b64decode(body)
        file = folder / f'{key}.webp'
        keep.add(file.name)
        if not file.is_file() or file.read_bytes() != data:
            file.write_bytes(data)
    for file in folder.iterdir():
        if file.name not in keep:
            file.unlink()
    return len(keep)


def write(db, folder):
    folder.mkdir(parents=True, exist_ok=True)
    for name, value in db.items():
        temp = folder / f'{name}.json.tmp'
        temp.write_text(json.dumps(value, ensure_ascii=False, separators=(',', ':')), encoding='utf-8')
        temp.replace(folder / f'{name}.json')


if __name__ == '__main__':
    db = load()
    photos = credits(db['tasks']) if PHOTOS.is_dir() else 0
    strip(db)
    if '--pack' in sys.argv:
        target = Path(sys.argv[sys.argv.index('--pack') + 1])
        write(db, target)
        print('Pack', target)
    else:
        write(db, ASSETS / 'data')
        print(f"Tasks {len(db['tasks'])}, plans {len(db['plans'])}, tips {len(db['tips'])}, icons {icons()}, photo credits {photos}")
