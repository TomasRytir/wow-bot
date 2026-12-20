from pathlib import Path
import struct
import sys
import tempfile
import unittest

TOOLS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(TOOLS))
from dbc import read_wdbc
from generate_spell_ranges import generate as generate_spell_ranges


def make_wdbc(rows, fields, *, record_size=None, strings=b""):
    record_size = fields * 4 if record_size is None else record_size
    packed_rows = b"".join(
        struct.pack("<" + "I" * fields, *row)
        + bytes(record_size - fields * 4)
        for row in rows
    )
    return (
        b"WDBC"
        + struct.pack("<4I", len(rows), fields, record_size, len(strings))
        + packed_rows
        + strings
    )


class WdbcReaderTests(unittest.TestCase):
    def read_bytes(self, content, **options):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "test.dbc"
            path.write_bytes(content)
            return read_wdbc(path, **options)

    def test_reads_raw_records_integer_rows_and_string_block(self):
        dbc = self.read_bytes(make_wdbc([(3, 7), (4, 8)], 2, strings=b"name\0"))

        self.assertEqual(dbc.integer_rows(), [(3, 7), (4, 8)])
        self.assertEqual(dbc.integer_rows(1), [(3,), (4,)])
        self.assertEqual(dbc.records[0], struct.pack("<2I", 3, 7))
        self.assertEqual(dbc.strings, b"name\0")

    def test_streams_padded_rows_without_copying_the_table(self):
        dbc = self.read_bytes(make_wdbc([(1, 2), (3, 4)], 2, record_size=12, strings=b"xyz"))
        self.assertEqual(list(dbc.iter_integer_rows(1)), [(1,), (3,)])
        self.assertEqual(list(dbc.iter_integer_rows()), [(1, 2), (3, 4)])
        self.assertEqual(list(dbc.iter_integer_rows(0)), [(), ()])
        with self.assertRaises(ValueError):
            dbc.iter_integer_rows(3)
        views = list(dbc.iter_records())
        self.assertTrue(all(view.obj is dbc.source for view in views))
        self.assertNotIn("records", vars(dbc))
        self.assertEqual(tuple(map(bytes, views)), dbc.records)

    def test_empty_table_has_no_rows_or_records(self):
        dbc = self.read_bytes(make_wdbc([], 0))
        self.assertEqual(dbc.integer_rows(), [])
        self.assertEqual(dbc.records, ())

    def test_strict_and_within_string_block_policies(self):
        content = make_wdbc([(1,)], 1, strings=b"x\0") + b"tail"

        with self.assertRaises(ValueError):
            self.read_bytes(content)
        self.assertEqual(
            self.read_bytes(content, string_block_policy="within").strings,
            b"x\0",
        )
        self.assertEqual(
            self.read_bytes(content, string_block_policy="ignore").strings,
            b"x\0tail",
        )

    def test_records_only_policy_keeps_legacy_talent_behavior(self):
        content = bytearray(make_wdbc([(1, 2)], 2))
        content[16:20] = struct.pack("<I", 100)

        dbc = self.read_bytes(bytes(content), minimum_fields=2, string_block_policy="ignore")
        self.assertEqual(dbc.integer_rows(), [(1, 2)])

    def test_rejects_invalid_header_truncated_record_and_field_mismatch(self):
        with self.assertRaises(ValueError):
            self.read_bytes(b"not a dbc")
        with self.assertRaises(ValueError):
            self.read_bytes(make_wdbc([(1, 2)], 2)[:-1])
        with self.assertRaises(ValueError):
            self.read_bytes(make_wdbc([(1,)], 1), minimum_fields=2)
        with self.assertRaises(ValueError):
            self.read_bytes(
                make_wdbc([(1,)], 1, record_size=8),
                require_exact_record_size=True,
            )

    def test_truncated_records_use_requested_error_type(self):
        with self.assertRaisesRegex(RuntimeError, "truncated records"):
            self.read_bytes(make_wdbc([(1,)], 1)[:-1], error_type=RuntimeError)

    def test_rejects_nonempty_table_with_zero_width_records(self):
        with self.assertRaisesRegex(ValueError, "unsupported record layout"):
            self.read_bytes(make_wdbc([()], 0))

    def test_custom_record_minimum_and_field_extent_policy(self):
        content = make_wdbc([(1, 2, 3)], 3, record_size=44)

        dbc = self.read_bytes(
            content,
            minimum_fields=3,
            minimum_record_bytes=44,
            validate_field_extent=False,
        )
        self.assertEqual(dbc.integer_rows(), [(1, 2, 3)])


class SpellRangeTests(unittest.TestCase):
    def test_requires_all_three_aura_fields(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "SpellRange.dbc").write_bytes(make_wdbc([(0,) * 6], 6))
            (root / "Spell.dbc").write_bytes(make_wdbc([(1,) * 97], 97))
            with self.assertRaisesRegex(RuntimeError, "layouts"):
                generate_spell_ranges(root)
            (root / "Spell.dbc").write_bytes(make_wdbc([(1,) * 98], 98))
            generate_spell_ranges(root)


if __name__ == "__main__":
    unittest.main()
