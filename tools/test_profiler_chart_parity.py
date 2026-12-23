#!/usr/bin/env python3
"""Compare the profiler pie chart's data and keys (F3+1) with the pinned client:
a real FilledProfileResults over random profiler entry trees, getTimes on every
path (each ResultField's shares bit for bit, their order, the unspecified
remainder, its colour and the chart's PERCENTAGE_FORMAT text), then
ProfilerPieChart.profilerPieChartKeyPress for random number keys, against
Horizon's FrameProfile and ProfilerChart on the same entries."""
import json
import random

try:
    from . import lab, oracle_harness as harness
except ImportError:
    import lab, oracle_harness as harness

NAMES = ['tick', 'render', 'gameRenderer', 'level', 'entities', 'blockEntities', 'chunks', 'sound', 'gui',
         'tick_mobs', 'tick_items', 'prepare', 'renderer', 'hud', 'r_passes', 'a', 'b', 'Zeta', 'zeta', 'z9',
         'update_world', 'occlusion', 'entity_geometry', 'pr_cleanup']
DURATIONS = [0, 1, 2, 3, 7, 97, 100, 125, 800, 1000, 4_000_000, 16_666_666, 33_333_333, 50_000_000]


def tree(rng, depth, parent, out, budget):
    """Entries under `parent`: its own duration first, then up to 9 children, every ancestor present."""
    for name in rng.sample(NAMES, rng.randrange(0, 10 if depth < 3 else 4)):
        path = parent + [name]
        roll = rng.random()
        if roll < 0.25:
            nanos = rng.choice(DURATIONS)
        elif roll < 0.5:
            nanos = rng.randrange(0, budget + 1)
        else:
            nanos = rng.randrange(0, max(1, budget // 3) + 1)
        out.append([path, nanos])
        if depth < 4 and rng.random() < 0.45:
            tree(rng, depth + 1, path, out, nanos if rng.random() < 0.8 else nanos * 2 + 5)


def cases(rng):
    # Ties broken by name, exact half-cent shares (12.125 %), a leaf, a zero total and children over their parent.
    yield dict(entries=[[[], 800], [['a'], 97], [['b'], 97], [['b', 'x'], 0], [['c'], 200]],
               queries=[[], ['a'], ['b'], ['b', 'x'], ['gone']], keys=[2, 1, 0, 3, 1, 0, 0, 9, 4])
    yield dict(entries=[[[], 10], [['a'], 9], [['b'], 6]], queries=[[]], keys=[1, 0, 2])
    yield dict(entries=[[[], 0], [['a'], 0]], queries=[[], ['a']], keys=[1, 1, 0])
    for _ in range(3000):
        root = rng.choice([0, 1, 1000, 16_666_666, rng.randrange(0, 10**10)])
        entries = [[[], root]]
        tree(rng, 1, [], entries, max(root, 1))
        if len(entries) == 1 and root == 0:
            # Horizon's chart holds no profile before its first collected frame (an empty root); vanilla's
            # always has the frame it just profiled.
            entries[0][1] = 1
        paths = [e[0] for e in entries]
        queries = rng.sample(paths, min(len(paths), 6)) + [rng.choice(paths) + ['missing']]
        keys = [rng.choice([0, 0, 1, 1, 2, 3, 4, 5, 6, 7, 8, 9]) for _ in range(rng.randrange(0, 16))]
        yield dict(entries=entries, queries=queries, keys=keys)


def make_cases(build):
    rng = random.Random(0x50494531)
    path = build / 'cases.jsonl'
    count = 0
    with path.open('w') as out:
        for case in cases(rng):
            out.write(json.dumps(case, separators=(',', ':')) + '\n')
            count += 1
    return path, count


def main():
    scope = ('FilledProfileResults.getTimes (percentage and globalPercentage bits, the unspecified remainder in '
             'float, the parent line, ResultField.compareTo order), ResultField.getColor, '
             'ProfilerPieChart.PERCENTAGE_FORMAT and profilerPieChartKeyPress on random entry trees. Horizon fills '
             'the tree from its own render-thread spans, whose names are not vanilla\'s; the drawing '
             '(ProfilerPieChart.extractRenderState, GuiProfilerChartRenderer) is checked in game.')
    harness.differential(
        'rust-profiler-chart-parity', 'VanillaProfilerChartOracle', 'profiler_chart_probe', make_cases, scope,
        sources=[lab.ROOT / 'crates/horizon-client/src/profiler_chart.rs'])


if __name__ == '__main__':
    main()
