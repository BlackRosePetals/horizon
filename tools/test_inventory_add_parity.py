#!/usr/bin/env python3
"""Compare the game-side inventory_add port with vanilla Inventory.add.

The Java oracle runs the shipped Inventory.add for damaged-classification
stacks and for equal-damaged, first-free-slot, full-inventory, merging and
unbreakable placements, printing each stack kind's isDamaged answer and
where the incoming stack lands. Horizon runs the same stacks through its
game-side inventory_add (classification recomputed from each stack's own
components, as add_stack_to_inventory does) and compares slot counts,
damage, the leftover count and the off hand. Inventory.add's boolean
convention differs from the port's, so placements and leftovers are the
compared behaviour.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import re
try:
    from . import lab, test_rust_parity as base
except ImportError:
    import lab
    import test_rust_parity as base

ORACLE = 'VanillaInventoryAddOracle'
TEST = 'inventory_add_matches_the_vanilla_oracle'
ROWS = [
    ('classify', 'sword_damaged'), ('classify', 'sword_undamaged'),
    ('classify', 'sword_unbreakable'), ('classify', 'stick_damage_only'),
    ('case', 'equal_damaged'), ('case', 'first_free'), ('case', 'full'),
    ('case', 'undamaged_merge'), ('case', 'unbreakable_merges'),
]


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--game', type=Path, default=lab.GAME)
    parser.add_argument('--java-only', action='store_true')
    args = parser.parse_args(argv)
    lab.GAME = args.game
    lab.config = lambda: (json.loads(lab.LOCK.read_text(encoding='utf-8')), args.game)
    lock, jars, libraries = base.verify_artifacts()
    build = lab.LOCAL / 'inventory-add-parity'
    classes = build / 'classes'
    classes.mkdir(parents=True, exist_ok=True)
    oracle = lab.ROOT / f'mods/horizon/src/test/java/dev/horizonlab/parity/{ORACLE}.java'
    sources = [Path(__file__), oracle,
               lab.ROOT / 'crates/horizon-client/src/game/items/inventory_add.rs',
               lab.ROOT / 'crates/horizon-client/src/game/items/held_items.rs',
               lab.ROOT / 'crates/horizon-client/src/stations.rs',
               lab.ROOT / 'tools/test_rust_parity.py',
               lab.ROOT / 'tools/lab.py']
    hashes = base.source_hashes(sources)
    env = dict(os.environ)
    env['PYTHONNOUSERSITE'] = '1'
    scratch = Path(lab._scratch_dir('inventory-add-cwd-'))
    cp = os.pathsep.join(map(str, [jars['server'], *libraries]))
    subprocess.run(['javac', '--release', str(lock['minecraft']['java_major']), '-proc:none',
                    '-cp', cp, '-d', str(classes), str(oracle)], cwd=scratch, env=env, check=True)
    expected = build / 'vanilla.txt'
    subprocess.run(['java', '-Xmx1G', '-cp', str(classes) + os.pathsep + cp,
                    f'dev.horizonlab.parity.{ORACLE}', str(expected)],
                   cwd=scratch, env=env, check=True)
    rows = expected.read_text(encoding='utf-8').splitlines()
    if [tuple(line.split()[:2]) for line in rows] != ROWS:
        raise AssertionError(f'Missing/extra actual Java records: {rows}')
    if args.java_only:
        base.ensure_sources_unchanged(sources, hashes)
        print('\n'.join(rows))
        return
    env['HORIZON_INVENTORY_ADD_ORACLE'] = str(expected.resolve())
    source = (lab.ROOT / 'crates/horizon-client/src/lib.rs').resolve()
    built = subprocess.run(['cargo', 'test', '--locked', '-p', 'horizon-client', '--lib', '--no-run',
                            '--message-format=json'],
                           cwd=lab.ROOT, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, encoding='utf-8')
    (build / 'horizon-client-build.jsonl').write_text(built.stdout, encoding='utf-8')
    found = []
    for line in built.stdout.splitlines():
        try:
            value = json.loads(line)
        except json.JSONDecodeError:
            continue
        if value.get('reason') == 'compiler-artifact' and value.get('executable') and value.get('profile', {}).get('test') and value.get('target', {}).get('kind') == ['lib'] and Path(value['target']['src_path']).resolve() == source:
            found.append(value['executable'])
    if built.returncode or len(set(found)) != 1:
        raise RuntimeError('horizon-client --lib artifact failure; see build log')
    ran = subprocess.run([found[0], TEST, '--include-ignored', '--nocapture'], cwd=scratch,
                         env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, encoding='utf-8')
    (build / 'inventory-add.log').write_text(ran.stdout, encoding='utf-8')
    print(ran.stdout)
    summary = re.search(r'test result: ok\. (\d+) passed; 0 failed;', ran.stdout)
    if ran.returncode or not summary or int(summary[1]) != 1:
        raise AssertionError(f'{TEST}: execution did not pass exactly one test')
    base.ensure_sources_unchanged(sources, hashes)
    lab.write_json(build / 'report.json', {'minecraft': lock['minecraft']['version'],
        'sources_sha256': hashes, 'executed_tests': {TEST: 1}, 'java_records': len(rows),
        'scope': 'Actual Inventory.add damaged classification and placement for the game-side inventory_add port; isolated inventories, no server/world loop.'})
    print('Game-side inventory_add placements match vanilla')


if __name__ == '__main__':
    main()
