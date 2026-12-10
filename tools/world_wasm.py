WAIT, WAKE = 1, 3

def uleb(buf, at):
    value = shift = 0
    while True:
        b = buf[at]
        at += 1
        value |= (b & 0x7F) << shift
        if not b & 0x80:
            return value, at
        shift += 7

def leb(value, width=0):
    out = bytearray()
    while True:
        b = value & 0x7F
        value >>= 7
        if value or len(out) + 1 < width:
            out.append(b | 0x80)
        else:
            out.append(b)
            return bytes(out)

def skip(buf, at, count):
    for _ in range(count):
        _, at = uleb(buf, at)
    return at

def next_op(buf, at):
    op = buf[at]
    at += 1
    if op in (0x02, 0x03, 0x04, 0x0C, 0x0D, 0x10, 0x12, 0xD0, 0xD2, 0x3F, 0x40, 0x41, 0x42) or 0x20 <= op <= 0x26:
        return op, skip(buf, at, 1), 0
    if op in (0x11, 0x13) or 0x28 <= op <= 0x3E:
        return op, skip(buf, at, 2), 0
    if op == 0x0E:
        n, at = uleb(buf, at)
        return op, skip(buf, at, n + 1), 0
    if op == 0x1C:
        n, at = uleb(buf, at)
        return op, skip(buf, at, n), 0
    if op == 0x43:
        return op, at + 4, 0
    if op == 0x44:
        return op, at + 8, 0
    if op == 0xFC:
        sub, at = uleb(buf, at)
        if sub > 17:
            raise ValueError("unknown instruction fc %d" % sub)
        return op, skip(buf, at, {8: 2, 10: 2, 12: 2, 14: 2}.get(sub, 0 if sub < 8 else 1)), 0
    if op == 0xFD:
        sub, at = uleb(buf, at)
        if sub <= 11 or sub in (92, 93):
            return op, skip(buf, at, 2), 0
        if sub in (12, 13):
            return op, at + 16, 0
        if 21 <= sub <= 34:
            return op, at + 1, 0
        if 84 <= sub <= 91:
            return op, skip(buf, at, 2) + 1, 0
        return op, at, 0
    if op == 0xFE:
        sub, at = uleb(buf, at)
        if sub == 3:
            return 0xFE00 | sub, at + 1, 0
        at = skip(buf, at, 1)
        offset, at = uleb(buf, at)
        return 0xFE00 | sub, at, offset
    if op <= 0x01 or op in (0x05, 0x0B, 0x0F, 0x1A, 0x1B, 0xD1) or 0x45 <= op <= 0xC4:
        return op, at, 0
    raise ValueError("unknown instruction %02x" % op)

def sections(buf):
    if buf[:8] != b"\0asm\1\0\0\0":
        raise ValueError("not a WebAssembly module")
    at = 8
    while at < len(buf):
        kind = buf[at]
        size, start = uleb(buf, at + 1)
        yield kind, buf[start:start + size]
        at = start + size

def read_imports(body):
    n, at = uleb(body, 0)
    functions, seek, flags = 0, None, None
    for _ in range(n):
        names = []
        for _ in range(2):
            size, at = uleb(body, at)
            names.append(body[at:at + size])
            at += size
        kind = body[at]
        at += 1
        if kind == 0:
            if names == [b"wasi_snapshot_preview1", b"fd_seek"]:
                seek = functions
            functions += 1
            at = skip(body, at, 1)
        elif kind == 2:
            flags = at
            at = skip(body, at + 1, 2 if body[at] & 1 else 1)
        else:
            raise ValueError("unexpected import kind %d" % kind)
    if seek is None or flags is None or body[flags] != 3:
        raise ValueError("the world module is not the threaded build this rewrite expects")
    return functions, seek, flags

def patch(module):
    parts = [(kind, body) for kind, body in sections(module) if kind != 0]
    by_kind = dict(parts)
    imported, seek, flags = read_imports(by_kind[2])
    start = uleb(by_kind[8], 0)[0] if 8 in by_kind else None

    types, types_at = uleb(by_kind[1], 0)
    wait_type, wake_type = types, types + 1
    defined, defined_at = uleb(by_kind[3], 0)
    wrappers = {}

    def wrapper(kind, offset):
        return imported + defined + wrappers.setdefault((kind, offset), len(wrappers))

    code = bytearray(by_kind[10])
    original = bytes(code)
    count, at = uleb(original, 0)
    code_at = at
    waits = wakes = 0
    for index in range(imported, imported + count):
        size, body_at = uleb(original, at)
        end = at = body_at + size
        body = original[body_at:end]
        if index == start or not any(op in body for op in (b"\xfe\x00", b"\xfe\x01", b"\xfe\x02")):
            continue
        pos = body_at
        groups, pos = uleb(original, pos)
        for _ in range(groups):
            pos = skip(original, pos, 1) + 1
        while pos < end:
            here = pos
            op, pos, offset = next_op(original, pos)
            if op == 0xFE02:
                raise ValueError("memory.atomic.wait64 is not supported")
            if op not in (0xFE00, 0xFE01):
                continue
            target = wrapper(WAIT if op == 0xFE01 else WAKE, offset)
            width = min(pos - here - 1, 5)
            call = b"\x10" + leb(target, width)
            if len(call) > pos - here:
                raise ValueError("no room for the call")
            code[here:pos] = call.ljust(pos - here, b"\x01")
            waits += op == 0xFE01
            wakes += op == 0xFE00
        if pos != end:
            raise ValueError("function %d did not decode" % index)

    bodies = b""
    for kind, offset in wrappers:
        add = b"\x41" + sleb(offset) + b"\x6a" if offset else b""
        if kind == WAIT:
            args = b"\x20\x00" + add + b"\x20\x02\x20\x01"
        else:
            args = b"\x20\x00" + add + b"\x20\x01\xad\x41\x00"
        body = b"\x00" + args + b"\x41" + sleb(kind) + b"\x10" + leb(seek) + b"\x0b"
        bodies += leb(len(body)) + body

    by_kind[1] = leb(types + 2) + by_kind[1][types_at:] + b"\x60\x03\x7f\x7f\x7e\x01\x7f" + b"\x60\x02\x7f\x7f\x01\x7f"
    by_kind[2] = by_kind[2][:flags] + b"\x01" + by_kind[2][flags + 1:]
    by_kind[3] = leb(defined + len(wrappers)) + by_kind[3][defined_at:] + b"".join(
        leb(wait_type if kind == WAIT else wake_type) for kind, _ in wrappers)
    by_kind[10] = leb(count + len(wrappers)) + bytes(code[code_at:]) + bodies

    out = bytearray(module[:8])
    for kind, _ in parts:
        out += bytes([kind]) + leb(len(by_kind[kind])) + by_kind[kind]
    print("world module: %d waits and %d wakes rewritten" % (waits, wakes))
    return bytes(out)

def sleb(value):
    out = bytearray()
    while True:
        b = value & 0x7F
        value >>= 7
        if value == 0 and not b & 0x40:
            out.append(b)
            return bytes(out)
        out.append(b | 0x80)
