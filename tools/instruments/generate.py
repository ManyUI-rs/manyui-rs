#!/usr/bin/env python3
"""Generate manyui-core's table of instrument traits (MUI-056).

Reads the pinned JSON Schemas of anywidget-instruments in `contract/` and
writes `crates/manyui-core/src/instrument/table.rs`: for each stage-1 kind,
the traits a document may carry with their type, bounds, enumerated values
and array sizes, and the traits refused because the host does not write
them. Run it from anywhere with `python3 -I tools/instruments/generate.py`;
`--check` fails when the file it would write differs from the one in the
tree. It uses the standard library only.

Rules (architecture/instruments.md, section 2):
- refused, whatever their writer: the framework traits, `_kind`, `label`,
  `ranges`, `_session`, `_heartbeat`, `skin`, `style`, `theme`, `size`,
  `tooltip`, `visible`, every colour (`*color`), and traits whose values are
  objects (stage 1 has no object value);
- kept: traits written by the host, and `value`, written by both in the
  contract and by the host in indicator mode;
- refused for their writer: every other trait (`derived`, `front`).
"""

import json
import pathlib
import sys

HERE = pathlib.Path(__file__).resolve().parent
CONTRACT = HERE / "contract"
OUT = HERE.parent.parent / "crates" / "manyui-core" / "src" / "instrument" / "table.rs"

CORE_ID = "https://anywidgetinstruments.github.io/anywidget-instruments/schema/instrument.schema.json"
CORE_COMMIT = "516d3967f186a5bbc03f54454e44656a8288a5be"
INDUSTRIAL_COMMIT = "aea871f9e9fb7b33a368b49752ca15300edb28fc"
VERSION = "0.1.0.dev0"

# Stage-1 kinds, in the order of the enum (section 5). `sparkline` is left
# out: its history is gathered by the front end from successive values, which
# a document, sent whole each time, cannot carry.
KINDS = [
    ("Gauge", "gauge"),
    ("Meter", "meter"),
    ("Dial", "dial"),
    ("Tank", "tank"),
    ("Thermometer", "thermometer"),
    ("Bargraph", "bargraph"),
    ("Fillslide", "fillslide"),
    ("Led", "led"),
    ("Stacklight", "stacklight"),
    ("Sevensegment", "sevensegment"),
    ("Analogindicator", "analogindicator"),
    ("Kpitile", "kpitile"),
]

REFUSED = {
    "_kind", "label", "ranges", "_session", "_heartbeat", "skin", "style",
    "theme", "size", "tooltip", "visible",
}


def load(path):
    with open(path, encoding="utf-8") as handle:
        return json.load(handle)


CORE = load(CONTRACT / "core" / "instrument.schema.json")
FRAMEWORK = set(CORE["x-awi-framework-traits"])


def resolve_ref(ref):
    if ref == CORE_ID:
        return CORE
    if ref.startswith(CORE_ID + "#/$defs/"):
        return CORE["$defs"][ref[len(CORE_ID + "#/$defs/"):]]
    return load(CONTRACT / "industrial" / ref)


def flatten(schema):
    """The properties of a schema, bases first, each overridden key merged."""
    props = {}
    for base in schema.get("allOf", []):
        for name, spec in flatten(resolve_ref(base["$ref"])).items():
            props[name] = dict(spec)
    for name, spec in schema.get("properties", {}).items():
        merged = dict(props.get(name, {}))
        merged.update(spec)
        props[name] = merged
    return props


class Unsupported(Exception):
    pass


def number_ty(spec, integer, nonfinite):
    for key in spec:
        if key.startswith("exclusive") or key in ("multipleOf", "x-awi-modulo"):
            raise Unsupported(key)
    return {
        "t": "Integer" if integer else "Number",
        "min": spec.get("minimum"),
        "max": spec.get("maximum"),
        "nonfinite": nonfinite,
    }


def ty_of(spec):
    """(type, nullable) of one trait or item spec, or Unsupported."""
    if "$ref" in spec:
        merged = dict(resolve_ref(spec["$ref"]))
        merged.update({k: v for k, v in spec.items() if k != "$ref"})
        merged.pop("$ref", None)
        return ty_of(merged)
    if "const" in spec:
        return {"t": "Enum", "values": [spec["const"]]}, False
    if "enum" in spec:
        values = [v for v in spec["enum"] if v is not None]
        if not all(isinstance(v, str) for v in values):
            raise Unsupported("enum")
        return {"t": "Enum", "values": values}, None in spec["enum"]
    if "anyOf" in spec:
        options = spec["anyOf"]
        nullable = any(o.get("type") == "null" for o in options)
        nonfinite = spec.get("x-awi-nonfinite", False)
        rest = [o for o in options if o.get("type") != "null" and "enum" not in o]
        if nonfinite and len(rest) == 1 and rest[0].get("type") == "number":
            return number_ty(spec, False, True), nullable
        # Strings or objects: stage 1 keeps the strings.
        strings = [o for o in rest if o.get("type") == "string"]
        if strings and all(o.get("type") in ("string", "object") for o in rest):
            return {"t": "Text"}, nullable
        raise Unsupported("anyOf")
    kind = spec.get("type")
    nullable = False
    if isinstance(kind, list):
        nullable = "null" in kind
        kinds = [k for k in kind if k != "null"]
        if len(kinds) != 1:
            raise Unsupported("type list")
        kind = kinds[0]
    if kind == "number":
        return number_ty(spec, False, spec.get("x-awi-nonfinite", False)), nullable
    if kind == "integer":
        return number_ty(spec, True, False), nullable
    if kind == "string":
        return {"t": "Text"}, nullable
    if kind == "boolean":
        return {"t": "Bool"}, nullable
    if kind == "array":
        if "prefixItems" in spec:
            raise Unsupported("prefixItems")
        item, item_nullable = ty_of(spec["items"])
        if item_nullable:
            raise Unsupported("nullable item")
        return {
            "t": "Array",
            "item": item,
            "min_items": spec.get("minItems", 0),
            "max_items": spec.get("maxItems"),
        }, nullable
    raise Unsupported(str(kind))


def table(kind):
    schema = load(CONTRACT / "industrial" / f"{kind}.schema.json")
    assert flatten(schema)["_kind"].get("const") == kind, kind
    kept, writer_refused = [], []
    for name, spec in sorted(flatten(schema).items()):
        if name in FRAMEWORK or name in REFUSED or name.endswith("color"):
            continue
        writer = spec.get("x-awi-writer")
        if writer != "host" and not (name == "value" and writer == "both"):
            writer_refused.append(name)
            continue
        try:
            ty, nullable = ty_of(spec)
        except Unsupported:
            # An object value (value_labels): refused in stage 1.
            continue
        kept.append((name, ty, nullable))
    return kept, writer_refused


def f64(value):
    if value is None:
        return "None"
    text = repr(float(value))
    return f"Some({text})"


class Writer:
    def __init__(self):
        self.items = []

    def ty(self, ty):
        t = ty["t"]
        if t in ("Number", "Integer"):
            fields = f"min: {f64(ty['min'])}, max: {f64(ty['max'])}"
            if t == "Number":
                fields += f", nonfinite: {'true' if ty['nonfinite'] else 'false'}"
            return f"Ty::{t} {{ {fields} }}"
        if t == "Text":
            return "Ty::Text"
        if t == "Bool":
            return "Ty::Bool"
        if t == "Enum":
            values = ", ".join(json.dumps(v, ensure_ascii=False) for v in ty["values"])
            return f"Ty::Enum(&[{values}])"
        if t == "Array":
            item = self.ty(ty["item"])
            index = len(self.items)
            self.items.append(item)
            max_items = ty["max_items"]
            max_text = "None" if max_items is None else f"Some({max_items})"
            return (
                f"Ty::Array {{ item: &ITEM_{index}, min_items: {ty['min_items']}, "
                f"max_items: {max_text} }}"
            )
        raise AssertionError(t)


def render():
    writer = Writer()
    kinds = []
    for variant, kind in KINDS:
        kept, refused = table(kind)
        specs = "\n".join(
            f"            TraitSpec {{ name: {json.dumps(name)}, ty: {writer.ty(ty)}, "
            f"nullable: {'true' if nullable else 'false'} }},"
            for name, ty, nullable in kept
        )
        refused_text = ", ".join(json.dumps(name) for name in refused)
        kinds.append(
            f"    KindSpec {{\n"
            f"        kind: InstrumentKind::{variant},\n"
            f"        traits: &[\n{specs}\n        ],\n"
            f"        not_host: &[{refused_text}],\n"
            f"    }},"
        )
    items = "\n".join(f"static ITEM_{i}: Ty = {item};" for i, item in enumerate(writer.items))
    return f"""// Generated by tools/instruments/generate.py from the JSON Schemas of
// anywidget-instruments {CORE_COMMIT} and
// anywidget-instruments-industrial {INDUSTRIAL_COMMIT}
// (contract version {VERSION}). Do not edit: change the generator.
//
// The schemas are Copyright (c) 2026, Sébastien Celles, under the
// BSD 3-Clause License; see tools/instruments/contract/LICENSE and
// INSTRUMENT_CONTRACT_NOTICE.

use super::{{InstrumentKind, KindSpec, TraitSpec, Ty}};

/// The contract version this table was generated from.
pub const INSTRUMENT_CONTRACT_VERSION: &str = "{VERSION}";

{items}

pub(crate) static KINDS: &[KindSpec] = &[
{chr(10).join(kinds)}
];
"""


def main():
    text = render()
    if "--check" in sys.argv[1:]:
        current = OUT.read_text(encoding="utf-8") if OUT.exists() else ""
        if current != text:
            print(f"{OUT} is out of date: run tools/instruments/generate.py", file=sys.stderr)
            return 1
        return 0
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(text, encoding="utf-8")
    return 0


if __name__ == "__main__":
    sys.exit(main())
