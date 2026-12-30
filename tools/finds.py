"""Collect where items are found (maps, containers, spawn groups) from the tarkov.help item pages.

Usage: python tools/finds.py CACHE_DIR
data/item-pages.json maps a game item id to the page name; pages are fetched once, slowly, into CACHE_DIR.
A page is used only when it shows the same game id, so a wrongly guessed page name is dropped.
Only facts are stored in data/finds.json: {id: {maps: [[name, places]], top: name, containers: [[name, places]], spawns: [[name, places]]}}.
Containers and spawn groups are those of the first map in the list, as the page gives them.
"""
import json, re, sys, time, urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def decode(page):
    out = []
    for chunk in re.findall(r'self\.__next_f\.push\(\[1,"(.*?)"\]\)</script>', page, flags=re.S):
        try:
            out.append(json.loads('"' + chunk + '"'))
        except ValueError:
            pass
    return ''.join(out)


def parse(page, item_id):
    own = re.search(r'og:image" content="[^"]*/items/([0-9a-f]{24})\.', page)
    if not own or own.group(1) != item_id:
        return None
    data = decode(page)
    at = data.find('"containers":[', data.find('ItemPageView_blockTitle'))
    start = data.rfind('{', 0, at) if at >= 0 else -1
    if start < 0:
        return {'maps': [], 'top': '', 'containers': [], 'spawns': []}
    try:
        props, _ = json.JSONDecoder().raw_decode(data[start:])
    except ValueError:
        return None
    maps = [[m['name'], m.get('qty') or 0] for m in props.get('maps') or []]
    return {
        'maps': maps,
        'top': maps[0][0] if maps else '',
        'containers': [[c['name'], c.get('qty') or 0] for c in props.get('containers') or []],
        'spawns': [[s['name'], s.get('qty') or 0] for s in props.get('spawns') or []],
    }


def main(cache):
    cache.mkdir(parents=True, exist_ok=True)
    pages = json.loads((ROOT / 'data' / 'item-pages.json').read_text(encoding='utf-8'))
    out, wrong, failed = {}, 0, 0
    for n, (item_id, name) in enumerate(sorted(pages.items())):
        file = cache / (name + '.html')
        if not file.exists():
            try:
                request = urllib.request.Request('https://tarkov.help/ru/item/' + name, headers={'User-Agent': 'Mozilla/5.0 tarkovs-secretary'})
                file.write_bytes(urllib.request.urlopen(request, timeout=40).read())
            except Exception:
                failed += 1
                continue
            time.sleep(0.4)
        info = parse(file.read_text(encoding='utf-8', errors='replace'), item_id)
        if info is None:
            wrong += 1
        elif info['maps'] or info['containers'] or info['spawns']:
            out[item_id] = info
        if n % 100 == 0:
            print(n, flush=True)
    (ROOT / 'data' / 'finds.json').write_text(json.dumps(out, ensure_ascii=False, indent=0), encoding='utf-8')
    print(f'Предметов с местами {len(out)} из {len(pages)}, не та страница {wrong}, не загрузилось {failed}')


if __name__ == '__main__':
    main(Path(sys.argv[1]))
