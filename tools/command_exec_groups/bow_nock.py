"""BowItem.use nock: FAIL without ammunition, a started draw with it.

Vanilla `BowItem.use` FAILs (no draw starts) when the player is not creative
and has no projectile; it CONSUMEs and starts using otherwise. The
no-ammunition case pins the FAIL by giving an arrow *after* the use: a draw
that never started still cannot shoot on release, while a draw started by
mistake would loose the newly given arrow. The ammunition case is the
control: the draw starts and the release looses the arrow.
"""
GROUP = 'bow nock fail'


def cases(cmd, setup):
    ops = setup('/kill @e[type=arrow]', '/clear @s', '/gamemode survival @s',
                '/fill 0 229 0 15 229 15 stone', '/tp @s 8.5 230 8.5 0 0')
    ops += setup('/clear @s',
                 '/item replace entity @s weapon.mainhand with minecraft:bow')
    ops += [
        {'op': 'use_item'},
        {'op': 'player_loop', 'label': 'bow no ammunition', 'n': 10},
        *setup('/give @s minecraft:arrow 1'),
        {'op': 'release_item'},
        cmd('/execute unless entity @e[type=arrow]', expect_result=1),
        cmd('/clear @s minecraft:arrow 0', expect_result=1),
    ]
    ops += setup('/clear @s',
                 '/item replace entity @s weapon.mainhand with minecraft:bow',
                 '/give @s minecraft:arrow 2')
    ops += [
        {'op': 'use_item'},
        {'op': 'player_loop', 'label': 'bow with arrow', 'n': 20},
        {'op': 'release_item'},
        cmd('/execute if entity @e[type=arrow]', expect_result=1),
        # One arrow loosed, one left (`/clear … 0` with none left fails).
        cmd('/clear @s minecraft:arrow 0', expect_result=1),
        *setup('/kill @e[type=arrow]'),
    ]
    return ops + setup('/clear @s', '/gamemode creative @s')
