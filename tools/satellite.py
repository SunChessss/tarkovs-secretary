"""Download the satellite pictures of the maps from Tarkov.dev and describe them in data/satellite.json.

Usage: python tools/satellite.py TARKOV_DEV_MAPS_JSON [plan ...]
TARKOV_DEV_MAPS_JSON is a saved src/data/maps.json of the tarkov-dev project.
Tiles of zoom 3 and 4 go to assets/sat/<plan>/<zoom>_<x>_<y>.jpg; empty tiles are skipped.
Needs Pillow. Existing files are not fetched again.
"""
import io, json, sys, time, urllib.error, urllib.request
from pathlib import Path
from math import cos, sin, radians
from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
ZOOMS = (3, 4)
BACK = (0x0e, 0x15, 0x18)


def place(plan, x, z):
    """The same as geo::xy in the program: a game point as fractions of the drawn plan."""
    (left, top), (right, bottom) = plan['bounds']
    if plan['rot'] == 90:
        return (bottom - z) / (bottom - top), (left - x) / (left - right)
    return (left - x) / (left - right), (z - top) / (bottom - top)


def frame(plan, view):
    """Where the whole tile square lies on the drawn plan, as fractions of its width and height."""
    size = view.get('tileSize') or 256
    a, b, c, d = view['transform']
    ang = radians(view['coordinateRotation'])
    out = []
    for px in (0, size):
        # A tile pixel is the game point turned by the angle, scaled and shifted: undo that.
        u, v = (px - b) / a, -(px - d) / c
        x, z = u * cos(ang) + v * sin(ang), -u * sin(ang) + v * cos(ang)
        out.extend(round(f, 6) for f in place(plan, x, z))
    return out


def fetch(url):
    request = urllib.request.Request(url, headers={'User-Agent': 'tarkovs-secretary'})
    for attempt in range(3):
        try:
            return urllib.request.urlopen(request, timeout=40).read()
        except urllib.error.HTTPError as error:
            if error.code in (403, 404):
                return None
        except OSError:
            pass
        time.sleep(2 + attempt * 3)
    raise SystemExit(f'cannot fetch {url}')


def main(source, only):
    upstream = json.loads(Path(source).read_text(encoding='utf-8'))
    plans = json.loads((ROOT / 'data' / 'plans.json').read_text(encoding='utf-8'))
    file = ROOT / 'data' / 'satellite.json'
    out = json.loads(file.read_text(encoding='utf-8')) if file.is_file() else {}
    for group in upstream:
        for view in group.get('maps', []):
            key = view.get('key')
            plan = plans.get(key)
            if view.get('projection') != 'interactive' or not plan or plan.get('tile') or not view.get('tilePath') or (only and key not in only):
                continue
            folder = ROOT / 'assets' / 'sat' / key
            folder.mkdir(parents=True, exist_ok=True)
            tiles = {}
            for zoom in ZOOMS:
                if zoom < (view.get('minZoom') or 0) or zoom > (view.get('maxZoom') or 9):
                    continue
                have = []
                for x in range(2 ** zoom):
                    for y in range(2 ** zoom):
                        target = folder / f'{zoom}_{x}_{y}.jpg'
                        empty = folder / f'{zoom}_{x}_{y}.none'
                        if not target.exists() and not empty.exists():
                            data = fetch(view['tilePath'].format(z=zoom, x=x, y=y))
                            time.sleep(0.05)
                            picture = Image.open(io.BytesIO(data)).convert('RGBA') if data else None
                            if picture is None or picture.getchannel('A').getextrema()[1] < 8:
                                empty.write_bytes(b'')
                            else:
                                flat = Image.new('RGB', picture.size, BACK)
                                flat.paste(picture, mask=picture.getchannel('A'))
                                flat.save(target, 'JPEG', quality=86)
                        if target.exists():
                            have.append(f'{x}_{y}')
                tiles[str(zoom)] = have
                print(key, zoom, len(have), flush=True)
            out[key] = {'frame': frame(plan, view), 'tiles': tiles, 'source': view['tilePath'].split('/maps/')[-1].split('/{')[0]}
            file.write_text(json.dumps(out, separators=(',', ':')), encoding='utf-8')
    for marker in (ROOT / 'assets' / 'sat').rglob('*.none'):
        marker.unlink()
    size = sum(f.stat().st_size for f in (ROOT / 'assets' / 'sat').rglob('*.jpg'))
    print(f'Satellite: {len(out)} plans, {size // 1048576} MB')


if __name__ == '__main__':
    main(sys.argv[1], sys.argv[2:])
