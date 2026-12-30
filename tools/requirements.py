"""Collect quest requirements (level, trader loyalty, Kappa mark) from the tarkov.help quest pages.

Usage: python tools/requirements.py CACHE_DIR [TARKOV_DEV_TASKS_JSON]
Pages are fetched once, slowly, and kept in CACHE_DIR; the result goes to data/requirements.json.
Only facts are stored: requirement lines, the Kappa mark and the previous quests.
"""
import html, json, re, sys, time, urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TAG = re.compile(r'<[^>]+>')


def text(fragment):
    return re.sub(r'\s+', ' ', html.unescape(TAG.sub('', fragment))).strip()


LOYALTY = re.compile(r'^Уровень лояльности\s*-\s*(\d+)\s*\((.+)\)$')


def parse(page):
    start = page.find('QuestDescription_root')
    block = page[start:page.find('</section>', start)] if start >= 0 else ''
    lines, kappa = [], False
    for p in re.findall(r'<p class="QuestDescription_requirementIconLine[^"]*">(.*?)</p>', block, re.S):
        if 'kappa.svg' in p:
            kappa = True
        else:
            lines.append(text(p))
    # The list of previous quests also holds the loyalty level as a pseudo quest.
    prev = []
    part = re.search(r'<h3>Предыдущие квесты.*?(?=<h3>|$)', block, re.S)
    for slug, name in re.findall(r'href="/ru/quest/([^"]+)"[^>]*>(.*?)</a>', part.group(0) if part else '', re.S):
        name = text(name).strip('«»').strip()
        loyalty = LOYALTY.match(name)
        if loyalty:
            line = f'Уровень лояльности: {loyalty.group(2)} {loyalty.group(1)} ур.'
            if line not in lines:
                lines.append(line)
        else:
            prev.append([slug, name])
    return {'kappa': kappa, 'lines': lines, 'prev': prev, 'found': start >= 0}


def add_upstream(out, tasks, file):
    """Loyalty levels from a saved https://json.tarkov.dev/regular/tasks for quests the pages do not cover."""
    data = json.loads(Path(file).read_text(encoding='utf-8'))['data']['tasks']
    data = data.values() if isinstance(data, dict) else data
    by_id = {t['id']: t for t in data}
    traders = json.loads((ROOT / 'data' / 'traders.json').read_text(encoding='utf-8'))
    added = 0
    for task in tasks:
        info = out.setdefault(task['id'], {'kappa': False, 'lines': [], 'prev': []})
        if any(line.startswith('Уровень лояльности') for line in info['lines']):
            continue
        for need in by_id.get(task['id'], {}).get('traderRequirements') or []:
            name = traders.get(need['trader'])
            name = name.get('n') if isinstance(name, dict) else name
            if need['requirementType'] == 'level' and name:
                info['lines'].append(f"Уровень лояльности: {name} {need['value']} ур.")
                added += 1
    print('Добавлено из Tarkov.dev:', added)


def main(cache, upstream=None):
    cache.mkdir(parents=True, exist_ok=True)
    tasks = json.loads((ROOT / 'data' / 'tasks.json').read_text(encoding='utf-8'))
    out, missing = {}, []
    for n, task in enumerate(tasks):
        url = task.get('guide') or ''
        if not url.startswith('https://tarkov.help/ru/quest/'):
            missing.append(task['n'])
            continue
        file = cache / (url.rsplit('/', 1)[1] + '.html')
        if not file.exists():
            try:
                request = urllib.request.Request(url, headers={'User-Agent': 'Mozilla/5.0 tarkovs-secretary'})
                file.write_bytes(urllib.request.urlopen(request, timeout=40).read())
            except Exception as error:
                missing.append(f"{task['n']} ({error})")
                continue
            time.sleep(0.4)
        info = parse(file.read_text(encoding='utf-8', errors='replace'))
        if not info.pop('found'):
            missing.append(task['n'] + ' (нет блока требований)')
            continue
        out[task['id']] = info
        if n % 50 == 0:
            print(n, flush=True)
    if upstream:
        add_upstream(out, tasks, upstream)
    (ROOT / 'data' / 'requirements.json').write_text(json.dumps(out, ensure_ascii=False, indent=0), encoding='utf-8')
    print(f'Заданий с данными {len(out)}, Каппа {sum(v["kappa"] for v in out.values())}, без данных {len(missing)}')
    for name in missing[:40]:
        print('  нет:', name)


if __name__ == '__main__':
    main(Path(sys.argv[1]), sys.argv[2] if len(sys.argv) > 2 else None)
