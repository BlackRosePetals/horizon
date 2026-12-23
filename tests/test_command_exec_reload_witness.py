"""Reload fixtures must observe their subjects absent before claiming a round trip."""

import unittest
from tools import command_exec_corpus as corpus
from tools.test_command_exec_parity import records


class ReloadWitnessTests(unittest.TestCase):
    def test_entity_reload_requires_every_subject_to_be_gone(self):
        cases = (
            (corpus.end_crystal_saved_motion(), '00003e7b', 5),
            (corpus.primed_tnt_base_fields(), '00004092', 3),
        )
        for ops, prefix, count in cases:
            with self.subTest(entity_uuid_prefix=prefix):
                unloaded = next(i for i, op in enumerate(ops)
                                if op.get('cmd', '').startswith('/execute unless loaded '))
                reloaded = next(i for i in range(unloaded + 1, len(ops))
                                if ops[i].get('cmd', '').startswith('/forceload add '))
                guards = [op for op in ops[unloaded + 1:reloaded]
                          if op.get('cmd', '').startswith('/execute unless entity ')]
                self.assertEqual(
                    [f'/execute unless entity {prefix}-0000-0000-0000-{n:04x}00000001'
                     for n in range(1, count + 1)],
                    [op['cmd'] for op in guards],
                )
                self.assertTrue(all(records(op) and op.get('expect_result') == 1 for op in guards))
