# AI disclosure: this file was generated almost entirely by AI

# Generates strfmt's formatters (format_int, format_hex, format_float, format_vec, format_byteslice,
# format_f64_shortest, format_f64) into stdlib/strfmt.tasm, between the `>>> gen_strfmt.py` markers:
#
#     python scripts/gen_strfmt.py
#
# The routines are written in a small IR (`Routine`) that prints TASM. There are three kinds:
# - helpers: leaf routines (they spawn nothing) that take their arguments through the remap of the spawn that calls
#   them, with `noremap:true`, so nothing a caller inherited reaches them. A helper can be called many times in one
#   tick; repeated calls with the same arguments get a dummy remap (9000 = 9001.., unused IDs) so no two spawns in a
#   tick are the same. Helpers never call helpers: the inner one wouldn't see the outer one's remapped parameters.
# - branches: routines run by an instant compare (ise, isge, ...), for the steps whose cells are all static.
# - the formatters, which call the other two.
#
# Decisions inside a routine are 0/1 numbers worked out with exact floor divisions (`fldiv`, modifier 1, so it
# doesn't matter in which order GD rounds):
#     [d == 0] = fldiv(1, |d| + 1)          [d >= 0] = fldiv(d + 2^30, 2^30)      (|d| < 2^30)
#     [v >= i] = fldiv(v + 32 - i, 32)       (0 <= v < 32)
# and a choice between two values is b + ind * (a - b).
#
# format_float works like zmij (Schubfach with one multiplication by a power of 10 per binary exponent), but exactly:
# - |x| is rounded to a float32 first. |x| = m * 2^-idx with m < 2^24 and idx = 0..149 (a timer holds at most 9,999,999 < 2^24). |x| is normalized
#   with exact multiplications by powers of 2 (a * 65536 while a < 128, and so on).
# - K = -floor(-idx * 315653 / 2^20) (zmij's formula for -floor(log10(2^-idx))), plus 1 for a power of 2 whose
#   lopsided interval needs it. Then v = |x| * 10^K = 4 m 5^K / 2^sigma with sigma = 2 + idx - K (1 to 106).
# - G = 5^K * 2^r, with sigma + r = 15 u (u = 1..8, r = 0..14): 5^K = 5^(8a) * 5^b, where 5^(8a) is one of 6 table
#   entries (in limbs of 15 bits) and 5^b * 2^r fits in one counter. X = 4 m G, R = X + 2G, L = X - delta G, and the
#   whole parts of v, of the upper bound and of the lower bound are limbs u and u + 1 of X, R and L. Whether their
#   fractions are 0, and how v's fraction compares to 1/2, come from the limbs below u. All of it is exact.
# - The result is the multiple of 10 in [L, R] if there is one, else s = floor(v) or s + 1 (the closer, ties to
#   even), like Schubfach; then trailing zeros are dropped and the digits are laid out by shifting them.
#
# format_f64_shortest is the same for all 53 bits of a timer: |x| = M * 2^-(idx + 29) with 2^52 <= M < 2^53 and
# idx = 0..172. (GD stores timers as float64, but rounds the write that creates one to a float32.) What's different:
# - M is in limbs of 15 bits, and so is 4M = a0..a3. sigma = 31 + idx - K (22 to 142).
# - X = 4 M G takes two passes of `col`, since a counter can only hold the sum of two products of limbs.
# - v's whole part has up to 57 bits (4 limbs), but the interval is less than 10 wide. So everything is worked out as a
#   distance from v's whole part, from the lowest limbs and v mod 10, and only then added to it.
# - The 17 digits come from dividing the 4 limbs by 10^4 three times.
#
# format_vec and format_byteslice write their output with mem_13bit, one memory call per tick: a state machine that
# reads an element, then writes its characters one per tick.
from pathlib import Path

STRFMT = Path(__file__).resolve().parent.parent / "stdlib" / "strfmt.tasm"
B = 1 << 15                             # limb base
OUT = 20                                # output cells of format_int, format_hex, format_float (__obuf0..__obuf19)
OUT64 = 29                              # format_f64_shortest's and format_f64's (__obuf0..__obuf28)
BUF = 8002                              # strfmt::output_buf_ptr
MEM_END = 8192                          # mem_13bit's last address: a list's output stops there
CHAR = {ch: ord(ch) for ch in "0.e-x[], "}
BIG = [5 ** (8 * a) for a in range(6)]  # the table: 5^0, 5^8, ..., 5^40
PREFIX = "__fmt_"
SPECIAL = {"t1", "c1", "c2", "output_buf_len"}
PUBLIC = {"list_busy"}                  # strfmt::list_busy, no prefix
NAMES = []                              # every item the generated code uses (all routines share them)
DUMMY_KEY = 9000                        # unused ID, remapped to make repeated helper calls differ


def limbs(x, n):
    out = []
    for _ in range(n):
        out.append(x % B)
        x //= B
    assert x == 0
    return out


# item names: `T_` names are timers, `OB<n>` output cells, the rest counters (all prefixed, and given an ID in
# the order they're first used)
def item(x):
    if isinstance(x, int):
        return str(x)
    if x.startswith("OB"):
        return f"__obuf{x[2:]}"
    if x in SPECIAL or x in PUBLIC:
        return x
    if x not in NAMES:
        NAMES.append(x)
    return PREFIX + x


# ---------------------------------------------------------------- the IR

class Routine:
    def __init__(self, name, params=(), doc=()):
        self.name, self.params, self.doc = name, list(params), list(doc)
        self.ops = []

    def op(self, kind, *args, note=""):
        self.ops.append((kind, args, note))

    def mov(self, d, a, note=""): self.op("mov", d, a, note=note)
    def abs(self, d, a, note=""): self.op("abs", d, a, note=note)
    def negabs(self, d, a, note=""): self.op("negabs", d, a, note=note)    # d = -|a|, fine for -2^31
    def add(self, d, a, b=None, note=""): self.op("add", d, a, b, note=note)    # d += a, or d = a + b
    def sub(self, d, a, b=None, note=""): self.op("sub", d, a, b, note=note)    # d -= a, or d = a - b
    def mul(self, d, a, b=None, acc=False, note=""): self.op("mul", d, a, b, acc, note=note)  # d *= a, d = a*b, d += a*b
    def fldiv(self, d, a, b, note=""): self.op("fldiv", d, a, b, note=note)    # d = floor(a / b), items
    def mulround(self, d, a, b, note=""): self.op("mulround", d, a, b, note=note)    # d = round(a * b)
    def divround(self, d, a, b, note=""): self.op("divround", d, a, b, note=note)    # d = round(a / b)

    # Creates a timer if it doesn't exist yet (then it's 0), and keeps its value if it does. GD rounds the write that
    # creates a timer to a float32; every later write stores a float64.
    def touch(self, t): self.op("mul", t, 1, None, False, note="create the timer, so that the next write isn't rounded")
    def div(self, d, a, b, note=""): self.op("div", d, a, b, note=note)        # d = a / b, items

    # runs a helper now, with its parameters remapped to args
    def call(self, helper, note="", **args):
        assert set(args) == set(helper.params), (helper.name, args)
        self.op("call", helper, args, note=note)

    # runs `routine` now if x <cmp> y (an instant compare)
    def branch(self, routine, cmp, x, y, note=""):
        self.op("branch", routine, cmp, x, y, note=note)

    # runs `routine` now, passing on what this routine inherited
    def jump(self, routine, note=""):
        self.op("jump", routine, note=note)

    # runs `routine` a tick later
    def later(self, routine, note=""):
        self.op("later", routine, note=note)

    def memread(self, d, addr):
        self.op("memread", d, addr)

    def memwrite(self, addr, v):
        self.op("memwrite", addr, v)

    # -------- derived ops (still plain item edits)
    # d = [x == 0], |x| < 2^30
    def eq0(self, d, x, nonneg=False, note=""):
        if nonneg:
            self.add("teq", x, "k1")
        else:
            self.abs("teq", x)
            self.add("teq", 1)
        self.fldiv(d, "k1", "teq", note=note)

    # d = [x >= 0], |x| < 2^30
    def ge0(self, d, x, note=""):
        self.add("teq", x, "kh")
        self.fldiv(d, "teq", "kh", note=note)

    # prefix<i> = [v >= i] for i = lo..hi, 0 <= v < 32
    def therm(self, prefix, v, lo, hi):
        self.mov("teq", v)
        self.add("teq", 32 - hi)
        for i in range(hi, lo - 1, -1):         # teq = v + 32 - i
            self.fldiv(f"{prefix}{i}", "teq", "k32")
            if i > lo:
                self.add("teq", 1)

    # d = ind ? a : b (a, b items)
    def select(self, d, ind, a, b, note=""):
        self.sub("tsel", a, b)
        if d == b:                              # in place: d += ind * (a - d)
            self.mul(d, "tsel", ind, acc=True, note=note)
        else:
            self.mul("tsel", "tsel", ind)
            self.add(d, b, "tsel", note=note)

    def tasm(self):
        lines = [f"; {d}" if d else ";" for d in self.doc] + [f"{self.name}:"]
        I = item
        seen = {}
        for kind, args, note in self.ops:
            pre = []
            if kind == "mov":
                line = f"mov {I(args[0])}, {I(args[1])}"
            elif kind == "abs":
                line = f"mov {I(args[0])}, {I(args[1])}    | resmode:+"
            elif kind == "negabs":
                line = f"mov {I(args[0])}, {I(args[1])}    | resmode:-"
            elif kind in ("add", "sub"):
                d, a, b = args
                if isinstance(b, int):      # there's no `add item, item, number`
                    pre.append(f"mov {I(d)}, {I(a)}")
                    line = f"{kind} {I(d)}, {b}"
                else:
                    line = f"{kind} {I(d)}, {I(a)}" + (f", {I(b)}" if b is not None else "")
            elif kind == "mul":
                d, a, b, acc = args
                line = f"mul {I(d)}, {I(a)}" + (f", {I(b)}" if b is not None else "") + ("    | iter:+" if acc else "")
            elif kind in ("mulround", "divround"):
                line = f"{kind[:3]} {I(args[0])}, {I(args[1])}, {I(args[2])}    | resmode:round"
            elif kind in ("fldiv", "div"):
                line = f"{kind} {I(args[0])}, {I(args[1])}, {I(args[2])}"
            elif kind == "call":
                helper, cargs = args
                remap = [f"{I(p)} = {I(cargs[p])}" for p in helper.params]
                key = (helper.name, tuple(remap))
                if key in seen:                 # the same call again: make the spawn differ
                    remap.append(f"{DUMMY_KEY} = {DUMMY_KEY + seen[key]}")
                seen[key] = seen.get(key, 0) + 1
                flags = "ordered:false delay:0 noremap:true" + (f" remap:{{ {', '.join(remap)} }}" if remap else "")
                line = f"spawn {helper.name}    | {flags}"
            elif kind == "branch":
                routine, cmp, x, y = args
                line = f"is{cmp} {routine.name}, {I(x)}, {I(y)}"
            elif kind == "jump":
                line = f"spawn {args[0].name}    | ordered:false delay:0"
            elif kind == "later":
                line = f"spawn {args[0].name}    | ordered:false"
            elif kind == "memread":
                d, addr = args
                pre.append(f"mov mem_13bit::ptrpos, {I(addr)}")
                pre.append("spawn mem_13bit::mem    | ordered:false noremap:true delay:0 "
                           "remap:{ mem_13bit::mem_end = mem_13bit::cread }")
                line = f"mov {I(d)}, mem_13bit::cmemreg"
            elif kind == "memwrite":
                addr, v = args
                pre.append(f"mov mem_13bit::ptrpos, {I(addr)}")
                pre.append(f"mov mem_13bit::cmemreg, {I(v)}")
                line = ("spawn mem_13bit::mem    | ordered:false noremap:true delay:0 "
                        "remap:{ mem_13bit::mem_end = mem_13bit::cwrite }")
            else:
                raise ValueError(kind)
            lines += ["    " + p for p in pre]
            lines.append("    " + line + (f"    ; {note}" if note else ""))
        return lines


# ---------------------------------------------------------------- helpers and branches

H = {}        # name -> Routine, in the order they're written


def helper(name, params, doc):
    r = Routine(f"__strfmt_{name}", params, doc)
    H[name] = r
    return r


def build_helpers():
    c = helper("consts", [], ["Sets the constants the formatters use.", "@0tick"])
    for k in (0, 1, 2, 3, 4, 8, 9, 10, 15, 16, 24, 32, 128, 255, 256, 624):
        c.mov(f"k{k}", k)
    c.mov("kb", 32768, note="2^15, the limb base")
    c.mov("k65535", 65535)
    c.mov("k_char0", CHAR["0"])
    c.mov("kdot", CHAR["."])
    c.mov("kh", 32768)
    c.mul("kh", 32768, note="2^30")
    for s, a in ((19, 8), (20, 16), (21, 32), (22, 64), (23, 128)):
        c.mov(f"k{s}", a)
        c.mul(f"k{s}", 65536, note=f"2^{s}")
    c.mov("klog", 78913)
    c.mul("klog", 4)
    c.add("klog", 1, note="315653 = log10(2) * 2^20, rounded up")

    d = helper("dec_digit", ["dd"], [
        "One decimal digit of n = w <= 0, from the lowest up: q = ceil(n / 10) = floor((n + 9) / 10),",
        "dd = 10q - n as a character, w = q. Counts digits in len (+1 while w isn't 0 yet) and, in tz, the",
        "zeros at the end (while z is 1).", "@param dd the cell for the digit", "@0tick"])
    d.add("tmp", "w", "k9")
    d.fldiv("q", "tmp", "k10")
    d.mul("dd", "q", "k10")
    d.sub("dd", "w")
    d.mov("w", "q")
    d.eq0("ind", "dd", nonneg=True)
    d.mul("z", "z", "ind")
    d.add("tz", "z")
    d.add("dd", "k_char0")
    d.sub("teq", "k1", "w")
    d.fldiv("ind", "k1", "teq", note="[w == 0]")
    d.add("len", 1)
    d.sub("len", "ind")

    h = helper("hex_digit", ["hd"], [
        "One hex digit of w, from the lowest up (w = floor(w / 16), so negative numbers come out in two's",
        "complement), as a character. Counts digits in len (+1 while w isn't 0 yet).",
        "@param hd the cell for the digit", "@0tick"])
    h.fldiv("q", "w", "k16")
    h.mul("tmp", "q", "k16")
    h.sub("hd", "w", "tmp")
    h.mov("w", "q")
    h.fldiv("af", "hd", "k10", note="1 for a to f")
    h.mul("af", "af", 39)
    h.add("hd", "af")
    h.add("hd", "k_char0")
    h.eq0("ind", "w")
    h.add("len", 1)
    h.sub("len", "ind")

    u = helper("up", ["uth", "ufm", "us"], [
        "Doubles the float in T_a us times (* (ufm + 1) = 2^us) if it's below uth, and adds us to e.", "@0tick"])
    u.fldiv("tmp", "T_a", "uth")
    u.eq0("ind", "tmp", nonneg=True)
    u.mul("f", "ind", "ufm")
    u.add("f", 1)
    u.mul("T_a", "T_a", "f")
    u.mul("e", "ind", "us", acc=True)

    p = helper("pow_bit", ["bk", "bf", "bo"], [
        "One bit of a power: if bprest >= bk (a power of 2, taken off bprest), bo *= bf + 1.", "@0tick"])
    p.fldiv("bit", "bprest", "bk")
    p.mul("tmp", "bit", "bk")
    p.sub("bprest", "tmp")
    p.mul("f", "bit", "bf")
    p.add("f", 1)
    p.mul("bo", "bo", "f")

    col = helper("col", ["cp0", "cq0", "cp1", "cq1", "cp2", "cq2", "co"], [
        "One column of a product in limbs of 15 bits: col = carry + cp0 cq0 + cp1 cq1 + cp2 cq2,",
        "co = col mod 2^15, carry = floor(col / 2^15).", "@0tick"])
    col.mov("col", "carry")
    for i in range(3):
        col.mul("col", f"cp{i}", f"cq{i}", acc=True)
    col.fldiv("carry", "col", "kb")
    col.mul("tmp", "carry", "kb")
    col.sub("co", "col", "tmp")

    wq = [f"wq{i}" for i in range(10)]
    w = helper("whole", wq + ["wlo", "whi", "wint", "wz"], [
        "Splits a number in limbs wq0..wq9 at limb u: wlo = limb u, whi = limb u + 1, wint = both,",
        "wz = the sum of the limbs below u (0 if the fraction is 0). eu<u> = [u == ..], tu<i> = [u >= i].",
        "@0tick"])
    w.mul("wlo", "eu1", wq[1])
    for k in range(2, 9):
        w.mul("wlo", f"eu{k}", wq[k], acc=True)
    w.mul("whi", "eu1", wq[2])
    for k in range(2, 9):
        w.mul("whi", f"eu{k}", wq[k + 1], acc=True)
    w.mul("wint", "whi", "kb")
    w.add("wint", "wlo")
    w.mov("wz", wq[0])
    for i in range(1, 8):
        w.mul("wz", wq[i], f"tu{i + 1}", acc=True)

    pt = helper("point", ["po", "pw", "pp", "pl", "pa"], [
        "One cell of the number with its point: po = pw before the point (pl = 1), '.' at it (pa - pl = 1),",
        "pp (the cell before) after it.", "@0tick"])
    pt.sub("tmp", "pw", "pp")
    pt.mul("tmp", "tmp", "pl")
    pt.add("po", "pp", "tmp")
    pt.sub("eqk", "pa", "pl")
    pt.sub("tmp", "kdot", "pp")
    pt.mul("po", "tmp", "eqk", acc=True)

    sx = helper("suffix", ["xo", "xk", "x0", "x1", "x2", "x3"], [
        "One cell of the exponent suffix (se, sm, sx, sy from position lenm on): keeps xo if xk = [lenm > c],",
        "then adds the suffix character for c - lenm; x<j> = [lenm >= c - j].", "@0tick"])
    sx.mul("xo", "xo", "xk")
    prev = "xk"
    for j, ch in enumerate(("se", "sm", "sx", "sy")):
        sx.sub("eqk", f"x{j}", prev)
        sx.mul("xo", "eqk", ch, acc=True)
        prev = f"x{j}"

    # branches: moving the cells wc0..wc15
    for k in (8, 4, 2, 1):
        r = helper(f"shl{k}", [], [f"Moves wc0..wc15 {k} to the left (filling with '0'), sh -= {k}.", "@0tick"])
        for c in range(16):
            r.mov(f"wc{c}", f"wc{c + k}" if c + k < 16 else "k_char0")
        r.sub("sh", k)
    for k in (4, 2, 1):
        r = helper(f"shr{k}", [], [f"Moves wc0..wc15 {k} to the right (filling with '0'), zsr -= {k}.", "@0tick"])
        for c in range(15, -1, -1):
            r.mov(f"wc{c}", f"wc{c - k}" if c >= k else "k_char0")
        r.sub("zsr", k)
    z = helper("float_zero", [], ["format_float of 0: \"0.0\".", "@0tick"])
    for i, ch in enumerate("0.0"):
        z.mov(f"OB{i}", CHAR[ch])
    z.mov("output_buf_len", 3)
    m = helper("float_minus", [], ["Puts a '-' in front of format_float's output.", "@0tick"])
    for c in range(OUT - 1, 0, -1):
        m.mov(f"OB{c}", f"OB{c - 1}")
    m.mov("OB0", CHAR["-"])
    m.add("output_buf_len", 1)

    core = helper("int_core", [], [
        "x in decimal, with a '-' if it's negative, in wc0..wc(ilen - 1).", "@0tick"])
    core.negabs("w", "x", note="n = -|x|: every int32 has one")
    core.fldiv("tmp", "x", "kh")
    core.fldiv("neg", "tmp", "k4")
    core.mul("neg", "neg", -1, note="[x < 0]")
    core.mov("len", 1)
    core.mov("z", 1)
    core.mov("tz", 0)
    for j in range(10):                     # digits right-aligned in wc1..wc10, wc0 is where the '-' goes
        core.call(H["dec_digit"], dd=f"wc{10 - j}")
    core.mov("wc0", "k_char0")
    core.mov("sh", 11)
    core.sub("sh", "len")
    core.sub("sh", "neg")
    shift_left(core)
    core.mov("tmp", CHAR["-"])
    core.select("wc0", "neg", "tmp", "wc0", note="the '-' replaces the leading 0")
    core.add("ilen", "len", "neg")


# wc0..wc15 move sh to the left (sh < 16)
def shift_left(r):
    for k in (8, 4, 2, 1):
        r.branch(H[f"shl{k}"], "ge", "sh", k)


# ---------------------------------------------------------------- the formatters

def gen_int():
    g = Routine("format_int", doc=[
        "Returns the given integer in decimal, with a '-' if it's negative (\"-2147483648\" to \"2147483647\").",
        "Output string starts at `strfmt::output_buf_ptr` and is `strfmt::output_buf_len` bytes long.",
        "@param c1 input integer", "@0tick"])
    g.call(H["consts"])
    g.mov("x", "c1")
    g.call(H["int_core"])
    for c in range(11):
        g.mov(f"OB{c}", f"wc{c}")
    g.mov("output_buf_len", "ilen")
    return g


def gen_hex():
    g = Routine("format_hex", doc=[
        "Returns the given integer in hexadecimal (lowercase, without 0x and leading zeros). Negative numbers are",
        "written in two's complement, like Rust's {:x}: -1 is \"ffffffff\".",
        "Output string starts at `strfmt::output_buf_ptr` and is `strfmt::output_buf_len` bytes long.",
        "@param c1 input integer", "@0tick"])
    g.call(H["consts"])
    g.mov("w", "c1")
    g.mov("len", 1)
    for j in range(8):                      # digits right-aligned in wc3..wc10
        g.call(H["hex_digit"], hd=f"wc{10 - j}")
    g.fldiv("tmp", "c1", "kh")
    g.fldiv("neg", "tmp", "k4")
    g.add("len", "neg", note="w stays -1 for a negative number, which counted one digit too many")
    g.mov("sh", 11)
    g.sub("sh", "len")
    shift_left(g)
    for c in range(8):
        g.mov(f"OB{c}", f"wc{c}")
    g.mov("output_buf_len", "len")
    return g


# T_a = |t1| * 2^e with 2^22 <= T_a < 2^23, exactly. If |t1| < 2^-149 (the smallest float32), it counts as 0: zero is 1
# (nz = 1 - zero), and T_a is 2^22 so that everything after this stays in range.
def normalize(g):
    up = H["up"]
    g.touch("T_a")
    g.abs("T_a", "t1")
    g.fldiv("hv", "T_a", "k23", note="a >= 2^23")
    g.add("f", "hv", "k1")
    g.div("T_a", "T_a", "f")
    g.mul("e", "hv", -1)
    for _ in range(10):
        g.call(up, uth="k128", ufm="k65535", us="k16", note="a * 2^16 while a < 2^7")
    for th, fm, s in (("kb", "k255", "k8"), ("k19", "k15", "k4"), ("k21", "k3", "k2"), ("k22", "k1", "k1")):
        g.call(up, uth=th, ufm=fm, us=s)
    g.fldiv("nz", "T_a", "k22")
    g.mov("tmp", 171)
    g.sub("tmp", "e")
    g.ge0("ok", "tmp")
    g.mul("nz", "nz", "ok")
    g.sub("zero", "k1", "nz", note="too small: 0")
    g.mul("T_a", "T_a", "nz")
    g.mul("T_a", "zero", "k22", acc=True)
    g.mul("e", "e", "nz")


# writes the digits in wc0.. (n of them, then '0's; the first one's exponent is p) to the output, up to __obuf<last>.
# An exponent suffix ends at __obuf<suffix_last> or earlier; keep is a length above that, that lenm can't have.
def layout(g, last, suffix_last, keep, kind):
    # ---- fixed (p >= -6) or exponent notation
    g.mov("tmp", "p")
    g.add("tmp", 6)
    g.ge0("fixed", "tmp")
    g.ge0("pos", "p")
    g.sub("tmp", "k1", "pos")
    g.mul("tmp", "tmp", "fixed")
    g.mul("zsr", "p", -1)
    g.mul("zsr", "zsr", "tmp", note="zeros in front: -p if p < 0 (fixed)")
    g.mov("zs", "zsr")
    g.mul("kp", "p", "pos")
    g.mul("kp", "kp", "fixed")
    g.add("kp", 1, note="where the point goes: max(p, 0) + 1 (fixed), 1 (exponent)")
    for k in (4, 2, 1):
        g.branch(H[f"shr{k}{kind}"], "ge", "zsr", k)
    # the point: out[c] = w[c] before kp, '.' at kp, w[c - 1] after
    g.therm("tk", "kp", 2, 8)                                    # tk<i> = [kp >= i], kp >= 1
    TK = lambda i: "k1" if i <= 1 else (f"tk{i}" if i <= 8 else "k0")
    g.mov("OB0", "wc0")
    for c in range(1, 9):
        g.call(H["point"], po=f"OB{c}", pw=f"wc{c}", pp=f"wc{c - 1}", pl=TK(c + 1), pa=TK(c))
    for c in range(9, last + 1):
        g.mov(f"OB{c}", f"wc{c - 1}")
    # length, fixed: max(n + zs, kp + 1) + 1
    g.add("lenf", "n", "zs")
    g.add("tmp", "kp", "k1")
    g.sub("tmp2", "lenf", "tmp")
    g.ge0("ind", "tmp2")
    g.select("lenf", "ind", "lenf", "tmp")
    g.add("lenf", 1)
    # exponent notation: the mantissa is n characters, + 1 for the point if n > 1, then e-, then 1 or 2 digits
    g.mul("absp", "p", -1)
    g.fldiv("et", "absp", "k10")
    g.mul("tmp", "et", "k10")
    g.sub("eo", "absp", "tmp")
    g.add("et", CHAR["0"])
    g.add("eo", CHAR["0"])
    g.mov("tmp", "absp")
    g.sub("tmp", 10)
    g.ge0("two", "tmp", note="2 exponent digits")
    g.mov("se", CHAR["e"])
    g.mov("sm", CHAR["-"])
    g.select("sx", "two", "et", "eo")
    g.mul("sy", "eo", "two")
    g.mov("tmp", "n")
    g.sub("tmp", 2)
    g.ge0("ind", "tmp")
    g.add("lenm", "n", "ind")
    g.sub("expn", "k1", "fixed")
    g.mov("tmp", keep)
    g.select("lenm", "expn", "lenm", "tmp", note=f"{keep} when fixed: keeps everything and adds nothing")
    g.therm("tm", "lenm", 2, suffix_last + 2)                                 # tm<i> = [lenm >= i]
    TM = lambda i: "k1" if i <= 1 else (f"tm{i}" if i <= suffix_last + 2 else "k0")
    for c in range(suffix_last, 0, -1):
        g.call(H["suffix"], xo=f"OB{c}", xk=TM(c + 1), x0=TM(c), x1=TM(c - 1), x2=TM(c - 2), x3=TM(c - 3))
    g.add("lene", "lenm", "two")
    g.add("lene", 3)
    g.select("output_buf_len", "fixed", "lenf", "lene")
    # ---- 0, and the '-'
    g.branch(H["float_zero"], "e", "zero", 1)
    g.fldiv("tmp", "t1", "k1")
    g.mul("tmp", "nz")
    g.branch(H[f"float_minus{kind}"], "l", "tmp", 0)


def gen_float():
    g = Routine("format_float", doc=[
        "Returns the given float as the shortest decimal that reads back as the same float32, rounded correctly.",
        "",
        "Written like the Rust port of zmij: \"1.0\", \"0.1\", \"12.5\", \"0.000001\", \"1e-7\",",
        "\"-1.5e-45\". Fixed notation when the first digit's exponent is -6 or more, else exponent notation.",
        "0 and -0 are both \"0.0\" (GD can't tell them apart). Works for any timer value (at most 9,999,999).",
        "A timer is a float64, unless its value comes from the write that created it: this rounds it to a float32 first.",
        "(A float64 below 1.2e-38 is rounded twice, so its last digit can be off.)",
        "Use `format_f64_shortest` for all of its digits.",
        "Output string starts at `strfmt::output_buf_ptr` and is `strfmt::output_buf_len` bytes long (at most 17).",
        "",
        "Generated by scripts/gen_strfmt.py.",
        "@param t1 input float", "@0tick"])
    g.call(H["consts"])
    col, bp = H["col"], H["pow_bit"]
    normalize(g)
    # ---- |x| = m * 2^-(e + 1), rounded to the 24 bits of a float32 (which can make it 2^24)
    g.mulround("m", "T_a", 2)
    g.fldiv("tmp", "m", "k23")
    g.sub("tmp", 1)
    g.sub("e", "tmp")
    g.mul("tmp", "tmp", "k23")
    g.sub("m", "tmp")
    # ---- below 2^-126: m = |x| * 2^149, e = 148
    g.mov("tmp", "e")
    g.sub("tmp", 149)
    g.ge0("subn", "tmp")
    g.mov("bprest", "e")
    g.sub("bprest", 148)
    g.mul("bprest", "bprest", "subn")
    g.sub("e", "bprest")
    g.mov("psub", 1)
    for k, fm in ((16, "k65535"), (8, "k255"), (4, "k15"), (2, "k3"), (1, "k1")):
        g.call(bp, bk=f"k{k}", bf=fm, bo="psub")
    g.divround("m", "m", "psub")
    g.add("idx", "e", "k1", note="|x| = m * 2^-idx")
    # ---- K, and the lopsided interval of a power of 2
    g.mul("tmp", "idx", "klog")
    g.mul("tmp", -1)
    g.fldiv("kk", "tmp", "k20", note="floor(log10(2^-idx))")
    g.sub("tmp", 131072)
    g.fldiv("kk3", "tmp", "k20", note="floor(log10(3/4 * 2^-idx))")
    g.sub("raise", "kk", "kk3")
    g.sub("tmp", "m", "k23")
    g.eq0("irr", "tmp", note="m == 2^23")
    g.mov("tmp", 148)
    g.sub("tmp", "idx")
    g.ge0("ok", "tmp", note="not the smallest normal, whose gaps are equal")
    g.mul("irr", "irr", "ok")
    g.mov("delta", 2)
    g.sub("delta", "irr")
    g.mul("kdec", "kk", -1)
    g.mul("tmp", "irr", "raise")
    g.add("kdec", "tmp", note="K")
    # ---- G = 5^K 2^r: 5^(8a) from the table, times 5^b 2^r in one counter
    g.mov("sigma", 2)
    g.add("sigma", "idx")
    g.sub("sigma", "kdec")
    g.mov("tmp", "sigma")
    g.add("tmp", 14)
    g.fldiv("u", "tmp", "k15", note="v's whole part starts at limb u")
    g.mul("r", "u", "k15")
    g.sub("r", "sigma")
    g.fldiv("a", "kdec", "k8")
    g.mul("tmp", "a", "k8")
    g.sub("bprest", "kdec", "tmp")
    g.mov("small", 1)
    for k, fm in ((4, "k624"), (2, "k24"), (1, "k4")):
        g.call(bp, bk=f"k{k}", bf=fm, bo="small", note="5^b")
    g.mov("bprest", "r")
    for k, fm in ((8, "k255"), (4, "k15"), (2, "k3"), (1, "k1")):
        g.call(bp, bk=f"k{k}", bf=fm, bo="small", note="2^r")
    g.fldiv("s2", "small", "kh")
    g.mul("tmp", "s2", "kh")
    g.sub("small", "tmp")
    g.mov("carry", 0)
    g.call(col, cp0="k1", cq0="small", cp1="k0", cq1="k0", cp2="k0", cq2="k0", co="s0")
    g.mov("s1", "carry")
    g.therm("ta", "a", 1, 5)
    ea = []
    for i in range(6):                                          # one-hot: ea<i> = [a == i]
        if i == 0:
            g.sub("ea0", "k1", "ta1")
        elif i == 5:
            g.mov("ea5", "ta5")
        else:
            g.sub(f"ea{i}", f"ta{i}", f"ta{i + 1}")
        ea.append(f"ea{i}")
    big_limbs = 7
    for j in range(big_limbs):
        first = True
        for i in range(6):
            v = limbs(BIG[i], big_limbs)[j]
            if v:
                g.mul(f"big{j}", ea[i], v, acc=not first)
                first = False
    big = lambda i: f"big{i}" if 0 <= i < big_limbs else "k0"
    G = [f"g{j}" for j in range(9)]
    g.mov("carry", 0)
    for j in range(9):
        g.call(col, cp0=big(j), cq0="s0", cp1=big(j - 1), cq1="s1", cp2=big(j - 2), cq2="s2", co=G[j])
    Gk = lambda j: G[j] if 0 <= j < 9 else "k0"
    # ---- X = 4 m G, R = X + 2G, L = X - delta G
    g.mul("a4", "m", 4)
    g.mov("carry", 0)
    g.call(col, cp0="k1", cq0="a4", cp1="k0", cq1="k0", cp2="k0", cq2="k0", co="a0")
    g.mov("a1", "carry")
    X = [f"x{j}" for j in range(10)]
    g.mov("carry", 0)
    for j in range(10):
        g.call(col, cp0="a0", cq0=Gk(j), cp1="a1", cq1=Gk(j - 1), cp2="k0", cq2="k0", co=X[j])
    R, L = [f"r{j}" for j in range(10)], [f"l{j}" for j in range(10)]
    g.mul("mdelta", "delta", -1)
    for Q, mult in ((R, "k2"), (L, "mdelta")):
        g.mov("carry", 0)
        for j in range(10):
            g.call(col, cp0="k1", cq0=X[j], cp1=mult, cq1=Gk(j), cp2="k0", cq2="k0", co=Q[j])
    # ---- whole parts and fractions: limbs u and u + 1 are the whole part
    g.therm("tu", "u", 2, 9)                                    # tu<i> = [u >= i], u >= 1
    for i in range(1, 9):
        g.sub(f"eu{i}", f"tu{i}" if i > 1 else "k1", f"tu{i + 1}")    # eu<i> = [u == i]
    whole = H["whole"]
    for Q, nm in ((X, "v"), (R, "r"), (L, "l")):
        g.call(whole, **{f"wq{i}": Q[i] for i in range(10)}, wlo=f"{nm}lo", whi=f"{nm}hi", wint=f"{nm}int",
               wz=f"{nm}z", note=f"{nm}'s whole part, and whether its fraction is 0")
    # the limbs shifted by one: limb u - 1 is the top of v's fraction, the limbs below it the rest
    g.call(whole, **{f"wq{i}": X[i - 1] if i else "k0" for i in range(10)}, wlo="vf", whi="junk", wint="junk2",
           wz="vlow")
    g.eq0("rzero", "rz", nonneg=True, note="R's fraction is 0")
    g.eq0("lzero", "lz", nonneg=True, note="L's fraction is 0")
    # ---- the integers in the interval: lmin..rmax (the bounds count if m is even)
    g.fldiv("tmp", "m", "k2")
    g.mul("tmp", "tmp", "k2")
    g.sub("odd", "m", "tmp")
    g.sub("even", "k1", "odd")
    g.add("lmin", "lint", "k1")
    g.mul("tmp", "lzero", "even")
    g.sub("lmin", "tmp")
    g.mul("tmp", "rzero", "odd")
    g.sub("rmax", "rint", "tmp")
    # ---- the multiple of 10 in it, else s or s + 1
    g.fldiv("sp", "rmax", "k10")
    g.mul("tmp", "sp", "k10")
    g.sub("tmp", "lmin")
    g.ge0("short", "tmp", note="10 sp is in the interval")
    g.mov("tmp", "vf")
    g.sub("tmp", 16385)
    g.ge0("above", "tmp", note="v's fraction > 1/2 (by its top limb)")
    g.mov("tmp", "vf")
    g.sub("tmp", 16384)
    g.eq0("tophalf", "tmp")
    g.eq0("lowzero", "vlow", nonneg=True)
    g.fldiv("tmp", "vint", "k2")
    g.mul("tmp", "tmp", "k2")
    g.sub("sodd", "vint", "tmp")
    g.sub("tie", "k1", "lowzero")                               # at exactly 1/2: up if s is odd
    g.mul("tmp", "lowzero", "sodd")
    g.add("tie", "tmp")
    g.mul("tie", "tie", "tophalf")
    g.add("up", "above", "tie", note="the closer one")
    g.sub("tmp", "vint", "lmin")
    g.ge0("sin", "tmp", note="s is in the interval")
    g.sub("tmp", "rmax", "vint")
    g.sub("tmp", 1)
    g.ge0("s1in", "tmp", note="s + 1 is")
    g.mul("up", "up", "s1in")
    g.sub("tmp", "k1", "sin")
    g.select("up", "tmp", "k1", "up", note="s isn't: s + 1")
    g.add("dlong", "vint", "up")
    g.select("dig", "short", "sp", "dlong", note="the digits D")
    g.sub("q10", "short", "kdec", note="D * 10^q10")
    # ---- digits of D, right-aligned in wc0..wc8; how many there are, and how many trailing zeros
    g.mul("w", "dig", -1)
    g.mov("len", 1)
    g.mov("z", 1)
    g.mov("tz", 0)
    for j in range(9):
        g.call(H["dec_digit"], dd=f"wc{8 - j}")
    g.sub("n", "len", "tz", note="digits without the trailing zeros")
    g.add("p", "q10", "len")
    g.sub("p", 1, note="exponent of the first digit")
    # left-aligned, with '0' after them
    for c in range(9, 16):
        g.mov(f"wc{c}", "k_char0")
    g.mov("sh", 9)
    g.sub("sh", "len")
    shift_left(g)
    layout(g, 15, 15, 16, "")
    return g


# ---------------------------------------------------------------- format_f64_shortest

DIGITS64, CELLS64 = 17, 27              # digits, and the cells that can be moved (format_f64 needs 27)
IDX64 = range(173)                      # |x| = m * 2^-idx for a float32 m * 2^-idx <= 9,999,999 with m >= 2^23


# the range of powers of 10 that format_f64_shortest needs
def f64_powers():
    ks = [(i + 29) * 315653 // 2 ** 20 for i in IDX64]              # K is this rounded up, or 1 more
    return min(ks), max(ks) + 2


def build_f64_helpers():
    c = helper("consts_f64", [], ["Sets the constants that only format_f64_shortest uses.", "@0tick"])
    c.mov("k7", 7)
    c.mov("k10000", 10000)

    pk = helper("pick", [f"pq{k}" for k in range(2, 11)] + ["pko"], [
        "pko = limb u of a number, out of pq2..pq10 (2 <= u <= 10). eu<k> = [u == k].", "@0tick"])
    for k in range(2, 11):
        pk.mul("pko", f"eu{k}", f"pq{k}", acc=k > 2)

    bl = helper("below", [f"bq{i}" for i in range(10)] + ["bz"], [
        "bz = [the limbs of a number below limb u are all 0], out of bq0..bq9 (2 <= u <= 10). tu<i> = [u >= i].",
        "@0tick"])
    bl.add("tmp", "bq0", "bq1")
    for i in range(2, 10):
        bl.mul("tmp", f"bq{i}", f"tu{i + 1}", acc=True)
    bl.eq0("bz", "tmp", nonneg=True)

    dv = helper("div_limb", ["dl"], [
        "One step of dividing limbs of 15 bits by 10^4, from the highest down: dl = floor((rem 2^15 + dl) / 10^4),",
        "rem = what's left.", "@0tick"])
    dv.mul("tmp", "rem", "kb")
    dv.add("tmp", "dl")
    dv.fldiv("dl", "tmp", "k10000")
    dv.mul("rem", "dl", "k10000")
    dv.sub("rem", "tmp", "rem")

    dg = helper("chunk_digit", ["cw", "cd"], [
        "One decimal digit of cw >= 0, from the lowest up: cd = cw mod 10 as a character, cw = floor(cw / 10).",
        "Counts the zeros at the end in tz (while z is 1).", "@0tick"])
    dg.fldiv("q", "cw", "k10")
    dg.mul("tmp", "q", "k10")
    dg.sub("cd", "cw", "tmp")
    dg.mov("cw", "q")
    dg.eq0("ind", "cd", nonneg=True)
    dg.mul("z", "z", "ind")
    dg.add("tz", "z")
    dg.add("cd", "k_char0")

    r = helper("drop0_f64", [], ["Drops the first of format_f64_shortest's 17 digits (a 0).", "@0tick"])
    for c in range(DIGITS64):
        r.mov(f"wc{c}", f"wc{c + 1}")
    for k in (4, 2, 1):
        r = helper(f"shr{k}_f64", [], [f"Moves wc0..wc{CELLS64 - 1} {k} to the right (filling with '0'), zsr -= {k}.",
                                       "@0tick"])
        for c in range(CELLS64 - 1, -1, -1):
            r.mov(f"wc{c}", f"wc{c - k}" if c >= k else "k_char0")
        r.sub("zsr", k)
    m = helper("float_minus_f64", [], ["Puts a '-' in front of format_f64_shortest's output.", "@0tick"])
    for c in range(OUT64 - 1, 0, -1):
        m.mov(f"OB{c}", f"OB{c - 1}")
    m.mov("OB0", CHAR["-"])
    m.add("output_buf_len", 1)


def gen_f64():
    g = Routine("format_f64_shortest", doc=[
        "Experimental. Like `format_float`, but for a float64: returns the shortest decimal that reads back as the same",
        "float64, rounded correctly. sqrt(2) is \"1.4142135623730951\".",
        "",
        "GD stores timers as float64, but rounds the write that creates a timer to a float32. If t1 was created by",
        "the write that set its value, this shows that rounding: 0.1 is \"0.10000000149011612\". To avoid it, write a 0 to",
        "the timer first.",
        "Can only be called once per tick: GD drops the spawns inside a second call, and the output is wrong.",
        "Same notation as `format_float`: fixed when the first digit's exponent is -6 or more, else exponent notation.",
        "0 and -0 are both \"0.0\" (GD can't tell them apart), and so is everything closer to 0 than 1.4e-45.",
        "Output string starts at `strfmt::output_buf_ptr` and is `strfmt::output_buf_len` bytes long (at most 25).",
        "",
        "Generated by scripts/gen_strfmt.py.",
        "@param t1 input float", "@0tick"])
    g.call(H["consts"])
    g.call(H["consts_f64"])
    col, bp, pick, below = H["col"], H["pow_bit"], H["pick"], H["below"]
    normalize(g)
    g.add("idx", "e", "k1", note="|x| = M * 2^-(idx + 29), with M = 2^30 T_a")
    # ---- M = 2^30 mhi + 2^15 m1 + m0
    g.touch("T_fr")
    g.fldiv("mhi", "T_a", "k1")
    g.sub("T_fr", "T_a", "mhi")
    for limb in ("m1", "m0"):
        g.mul("T_fr", 32768)
        g.fldiv(limb, "T_fr", "k1")
        g.sub("T_fr", limb)
    g.fldiv("tmp", "m0", "k2")
    g.mul("tmp", "tmp", "k2")
    g.sub("odd", "m0", "tmp")
    g.sub("even", "k1", "odd")
    # ---- K, and the lopsided interval of a power of 2
    g.mov("tmp", "idx")
    g.add("tmp", 29)
    g.mul("tmp", "tmp", "klog")
    g.mul("tmp", -1)
    g.fldiv("kk", "tmp", "k20", note="floor(log10(2^-(idx + 29)))")
    g.sub("tmp", 131072)
    g.fldiv("kk3", "tmp", "k20", note="floor(log10(3/4 * 2^-(idx + 29)))")
    g.sub("raise", "kk", "kk3")
    g.sub("tmp", "mhi", "k22")
    g.add("tmp", "m1")
    g.add("tmp", "m0")
    g.eq0("irr", "tmp", nonneg=True, note="M == 2^52")
    g.mov("delta", 2)
    g.sub("delta", "irr")
    g.mul("kdec", "kk", -1)
    g.mul("tmp", "irr", "raise")
    g.add("kdec", "tmp", note="K")
    # ---- G = 5^K 2^r: 5^(8a) from the table, times 5^b 2^r in one counter
    g.mov("sigma", "idx")
    g.add("sigma", 31)
    g.sub("sigma", "kdec")
    g.mov("tmp", "sigma")
    g.add("tmp", 14)
    g.fldiv("u", "tmp", "k15", note="v's whole part starts at limb u")
    g.mul("r", "u", "k15")
    g.sub("r", "sigma")
    g.fldiv("a", "kdec", "k8")
    g.mul("tmp", "a", "k8")
    g.sub("bprest", "kdec", "tmp")
    g.mov("small", 1)
    for k, fm in ((4, "k624"), (2, "k24"), (1, "k4")):
        g.call(bp, bk=f"k{k}", bf=fm, bo="small", note="5^b")
    g.mov("bprest", "r")
    for k, fm in ((8, "k255"), (4, "k15"), (2, "k3"), (1, "k1")):
        g.call(bp, bk=f"k{k}", bf=fm, bo="small", note="2^r")
    one = dict(cp1="k0", cq1="k0", cp2="k0", cq2="k0")
    g.fldiv("s2", "small", "kh")
    g.mul("tmp", "s2", "kh")
    g.sub("small", "tmp")
    g.mov("carry", 0)
    g.call(col, cp0="k1", cq0="small", **one, co="s0")
    g.mov("s1", "carry")
    kmin, kmax = f64_powers()
    amin, amax = kmin // 8, kmax // 8
    g.therm("ta", "a", amin + 1, amax)
    for i in range(amin, amax + 1):                             # one-hot: ea<i> = [a == i]
        if i == amin:
            g.sub(f"ea{i}", "k1", f"ta{i + 1}")
        elif i == amax:
            g.mov(f"ea{i}", f"ta{i}")
        else:
            g.sub(f"ea{i}", f"ta{i}", f"ta{i + 1}")
    big_limbs = ((5 ** (8 * amax)).bit_length() + 14) // 15
    for j in range(big_limbs):
        first = True
        for i in range(amin, amax + 1):
            v = limbs(5 ** (8 * i), big_limbs)[j]
            if v:
                g.mul(f"big{j}", f"ea{i}", v, acc=not first)
                first = False
    big = lambda i: f"big{i}" if 0 <= i < big_limbs else "k0"
    n_g = big_limbs + 2
    Gk = lambda j: f"g{j}" if 0 <= j < n_g else "k0"
    g.mov("carry", 0)
    for j in range(n_g):
        g.call(col, cp0=big(j), cq0="s0", cp1=big(j - 1), cq1="s1", cp2=big(j - 2), cq2="s2", co=f"g{j}")
    # ---- X = 4 M G, R = X + 2G, L = X - delta G
    g.mov("carry", 0)
    for j, limb in enumerate(("m0", "m1", "mhi")):
        g.call(col, cp0="k4", cq0=limb, **one, co=f"a{j}")
    g.mov("a3", "carry")
    n_x = 14                                                    # u + 3 is at most 13
    X = [f"x{j}" for j in range(n_x)]
    g.mov("carry", 0)
    for j in range(n_x):
        g.call(col, cp0="a0", cq0=Gk(j), cp1="a1", cq1=Gk(j - 1), cp2="k0", cq2="k0", co=X[j])
    g.mov("carry", 0)
    for j in range(2, n_x):
        g.call(col, cp0="k1", cq0=X[j], cp1="a2", cq1=Gk(j - 2), cp2="a3", cq2=Gk(j - 3), co=X[j])
    # only the limbs up to u are needed
    R, L = [f"r{j}" for j in range(11)], [f"l{j}" for j in range(11)]
    g.mul("mdelta", "delta", -1)
    for Q, mult in ((R, "k2"), (L, "mdelta")):
        g.mov("carry", 0)
        for j in range(11):
            g.call(col, cp0="k1", cq0=X[j], cp1=mult, cq1=Gk(j), cp2="k0", cq2="k0", co=Q[j])
    # ---- v's whole part (limbs u to u + 3), the lowest limb of the bounds' whole parts, and the fractions
    g.therm("tu", "u", 2, 11)                                   # tu<i> = [u >= i]
    for i in range(2, 11):
        g.sub(f"eu{i}", f"tu{i}", f"tu{i + 1}")                 # eu<i> = [u == i]
    for i in range(4):
        g.call(pick, **{f"pq{k}": X[k + i] for k in range(2, 11)}, pko=f"v{i}", note=f"v's whole part, limb {i}")
    g.call(pick, **{f"pq{k}": R[k] for k in range(2, 11)}, pko="rlo")
    g.call(pick, **{f"pq{k}": L[k] for k in range(2, 11)}, pko="llo")
    g.call(pick, **{f"pq{k}": X[k - 1] for k in range(2, 11)}, pko="vf", note="the top limb of v's fraction")
    g.call(below, **{f"bq{i}": L[i] for i in range(10)}, bz="lzero", note="L's fraction is 0")
    g.call(below, **{f"bq{i}": R[i] for i in range(10)}, bz="rzero", note="R's fraction is 0")
    g.call(below, **{f"bq{i}": X[i - 1] if i else "k0" for i in range(10)}, bz="lowzero",
           note="the rest of v's fraction is 0")
    # ---- the integers in the interval, as distances from s = floor(v): dmin..dmax (the bounds count if M is even)
    for d, a, b in (("dmax", "rlo", "v0"), ("dmin", "v0", "llo")):
        g.sub("tsel", a, b)                                     # mod 2^15
        g.fldiv("tmp", "tsel", "kb")
        g.mul("tmp", "tmp", "kb")
        g.sub(d, "tsel", "tmp")
    g.mul("dmin", -1)
    g.add("dmin", 1)
    g.mul("tmp", "lzero", "even")
    g.sub("dmin", "tmp")
    g.mul("tmp", "rzero", "odd")
    g.sub("dmax", "tmp")
    # ---- the multiple of 10 in it, else s or s + 1
    g.add("tsel", "v0", "dmax")                                 # 2^15, 2^30, 2^45 mod 10 are 8, 4, 2
    g.mul("tsel", "v1", 8, acc=True)
    g.mul("tsel", "v2", 4, acc=True)
    g.mul("tsel", "v3", 2, acc=True)
    g.fldiv("tmp", "tsel", "k10")
    g.mul("tmp", "tmp", "k10")
    g.sub("tsel", "tmp", note="the last digit of the highest integer")
    g.sub("dten", "dmax", "tsel")
    g.sub("tmp", "dten", "dmin")
    g.ge0("short", "tmp", note="the multiple of 10 below it is in the interval")
    g.mov("tmp", "vf")
    g.sub("tmp", 16385)
    g.ge0("above", "tmp", note="v's fraction > 1/2 (by its top limb)")
    g.mov("tmp", "vf")
    g.sub("tmp", 16384)
    g.eq0("tophalf", "tmp")
    g.fldiv("tmp", "v0", "k2")
    g.mul("tmp", "tmp", "k2")
    g.sub("sodd", "v0", "tmp")
    g.sub("tie", "k1", "lowzero")                               # at exactly 1/2: up if s is odd
    g.mul("tmp", "lowzero", "sodd")
    g.add("tie", "tmp")
    g.mul("tie", "tie", "tophalf")
    g.add("up", "above", "tie", note="the closer one")
    g.mul("tmp", "dmin", -1)
    g.ge0("sin", "tmp", note="s is in the interval")
    g.sub("tmp", "dmax", "k1")
    g.ge0("s1in", "tmp", note="s + 1 is")
    g.mul("up", "up", "s1in")
    g.sub("tmp", "k1", "sin")
    g.select("up", "tmp", "k1", "up", note="s isn't: s + 1")
    g.select("up", "short", "dten", "up")
    g.add("v0", "up", note="the digits D = v0..v3, times 10^-K")
    # ---- D in chunks: 5, 4, 4 and 4 digits
    for i, top in ((0, 3), (1, 2), (2, 1)):
        g.mov("rem", 0)
        for j in range(top, -1, -1):
            g.call(H["div_limb"], dl=f"v{j}")
        g.mov(f"ch{i}", "rem")
    g.mul("ch3", "v1", "kb")
    g.add("ch3", "v0")
    # ---- its digits in wc0..wc16; D has 16 or 17 (it's at least 2^52)
    g.mov("z", 1)
    g.mov("tz", 0)
    for j in range(DIGITS64):
        g.call(H["chunk_digit"], cw=f"ch{min(j // 4, 3)}", cd=f"wc{DIGITS64 - 1 - j}")
    for c in range(DIGITS64, CELLS64):
        g.mov(f"wc{c}", "k_char0")
    g.sub("tmp", "wc0", "k_char0")
    g.eq0("drop", "tmp", nonneg=True)
    g.mov("len", DIGITS64)
    g.sub("len", "drop")
    g.branch(H["drop0_f64"], "e", "drop", 1)
    g.sub("n", "len", "tz", note="digits without the trailing zeros")
    g.sub("p", "len", "kdec")
    g.sub("p", 1, note="exponent of the first digit")
    layout(g, 23, 21, 24, "_f64")
    return g


# ---------------------------------------------------------------- format_f64

FRAC_DIGITS = 20


def build_fixed_helpers():
    d = helper("frac_digit", ["cd"], [
        "The next decimal digit of the fraction T_a (0 <= T_a < 1) as a character: T_a *= 10, cd = floor(T_a),",
        "T_a -= cd. The digit comes from the stored (rounded) T_a, so it's always 0 to 9 and fits what's left.",
        "fi counts the digits, flen is how many there are up to the last one that isn't 0.", "@0tick"])
    d.mul("T_a", 10)
    d.fldiv("cd", "T_a", "k1")
    d.sub("T_a", "cd")
    d.add("fi", 1)
    d.eq0("ind", "cd", nonneg=True)
    d.sub("ind", "k1", "ind")
    d.select("flen", "ind", "fi", "flen")
    d.add("cd", "k_char0")


def gen_fixed():
    g = Routine("format_f64", doc=[
        "Experimental. Returns the given float in fixed notation, with up to 20 digits after the point: \"0.5\",",
        "\"-12.75\", \"1.41421356237309492343\". Zeros at the end are left out, except the one in \"1.0\".",
        "",
        "The simple way: the integer part is written like `format_int` does, then each digit of the fraction is",
        "floor(x * 10), 20 times. The digits are cut off, not rounded. The digits after the first 16 or so only show",
        "which float64 is in the timer. Below 4, rounding can add an error of about 1e-16. Unlike",
        "`format_f64_shortest`, it isn't the shortest decimal, and very small numbers are \"0.0\" (or \"-0.0\").",
        "Output string starts at `strfmt::output_buf_ptr` and is `strfmt::output_buf_len` bytes long (at most 29).",
        "",
        "Generated by scripts/gen_strfmt.py.",
        "@param t1 input float", "@0tick"])
    g.call(H["consts"])
    g.touch("T_a")
    g.abs("T_a", "t1")
    # ---- the integer part, at most 7 digits
    g.fldiv("x", "T_a", "k1")
    g.sub("T_a", "x", note="the fraction")
    g.call(H["int_core"])
    for c in range(7):
        g.mov(f"ic{c}", f"wc{c}")
    # ---- the point and the fraction, moved to the right to make room for the integer part
    g.mov("fi", 0)
    g.mov("flen", 1, note="at least one digit")
    g.mov("wc0", "kdot")
    for i in range(1, FRAC_DIGITS + 1):
        g.call(H["frac_digit"], cd=f"wc{i}")
    for c in range(FRAC_DIGITS + 1, CELLS64):
        g.mov(f"wc{c}", "k_char0")
    g.sub("zsr", "ilen", "k1")
    for k in (4, 2, 1):
        g.branch(H[f"shr{k}_f64"], "ge", "zsr", k)
    g.therm("ti", "ilen", 2, 7)                                 # ti<i> = [ilen >= i]
    g.mov("OB0", "ic0")
    for c in range(1, 7):
        g.select(f"OB{c}", f"ti{c + 1}", f"ic{c}", f"wc{c - 1}")
    for c in range(7, CELLS64 + 1):
        g.mov(f"OB{c}", f"wc{c - 1}")
    g.add("output_buf_len", "ilen", "flen")
    g.add("output_buf_len", 1)
    g.fldiv("tmp", "t1", "k1")
    g.branch(H["float_minus_f64"], "l", "tmp", 0)
    return g


# format_vec and format_byteslice, and the state machine they share
def gen_lists():
    start = Routine("__strfmt_list_start", doc=["Starts a list: the output is \"[\" so far.", "@0tick"])
    tick = Routine("__strfmt_list_tick", doc=[
        "One tick of a list: writes the next character, or reads the next element, or writes the ']'.",
        "Exactly one mem_13bit call."])
    write = Routine("__strfmt_list_write", doc=[
        "Writes the first character in the queue q0..q13 to the output, and the next tick runs.", "@0tick"])
    read = Routine("__strfmt_list_read", doc=[
        "Reads the next element, and puts \", \" and its text in the queue.", "@0tick"])
    first = Routine("__strfmt_list_first", doc=["The first element has no \", \" in front.", "@0tick"])
    close = Routine("__strfmt_list_close", doc=["Writes the ']': the list is done.", "@0tick"])
    stop = Routine("__strfmt_list_stop", doc=["The output reached the end of memory: the list is cut off here.",
                                           "@0tick"])
    entries = []
    for name, mode, doc in (("format_vec", 0, ["vector", "ints, like format_int: \"[1, -20, 300]\""]),
                            ("format_byteslice", 1, ["byte slice", "bytes in hex: \"[0x0a, 0xff]\" "
                                                     "(only the low byte of each counter)"])):
        e = Routine(name, doc=[
            f"Returns the {doc[0]} at c1 (address of the first element, c2 elements) as a list of {doc[1]}.",
            f"Empty: \"[]\". Output string starts at `strfmt::output_buf_ptr` and is `strfmt::output_buf_len` bytes",
            f"long; it ends at the last memory address ({MEM_END}), so a list longer than {MEM_END - BUF + 1} "
            "characters is cut off there.",
            "It uses mem_13bit, which GD runs once per tick, to read each element and write each character: it",
            "takes a tick per element and per character, plus 2. `strfmt::list_busy` is 1 until it's done. Don't",
            "use mem_13bit or another strfmt formatter until then.",
            "@param c1 address of the first element", "@param c2 number of elements",
            "@mustwait `c2 + strfmt::output_buf_len + 2`"])
        e.mov("lmode", mode)
        e.mov("lbase", "c1")
        e.mov("lleft", "c2")
        e.jump(start)
        entries.append(e)

    start.call(H["consts"])
    start.mov("lfirst", 1)
    start.mov("laddr", BUF)
    start.mov("output_buf_len", 0)
    start.mov("q0", CHAR["["])
    start.mov("qlen", 1)
    start.mov("list_busy", 1)
    start.jump(tick)

    tick.branch(stop, "g", "laddr", MEM_END)
    tick.eq0("nx", "qlen", nonneg=True, note="queue empty")
    tick.add("st", "lleft", "k2")
    tick.mul("st", "st", "nx", note="0: write, 1: done, 2: no elements left, more: read one")
    tick.branch(write, "ne", "qlen", 0)
    tick.branch(close, "e", "st", 2)
    tick.branch(read, "g", "st", 2)

    write.memwrite("laddr", "q0")
    for c in range(13):
        write.mov(f"q{c}", f"q{c + 1}")
    write.sub("qlen", 1)
    write.add("laddr", 1)
    write.add("output_buf_len", 1)
    write.later(tick)

    read.memread("val", "lbase")
    read.add("lbase", 1)
    read.sub("lleft", 1)
    # as a byte: 0xNN (format_vec overwrites it)
    read.fldiv("tmp", "val", "k256")
    read.mul("tmp", "tmp", "k256")
    read.sub("w", "val", "tmp", note="the low byte")
    read.call(H["hex_digit"], hd="wc3")
    read.call(H["hex_digit"], hd="wc2")
    read.mov("wc0", CHAR["0"])
    read.mov("wc1", CHAR["x"])
    read.mov("ilen", 4)
    read.mov("x", "val")
    read.branch(H["int_core"], "e", "lmode", 0)
    read.mov("q0", CHAR[","])
    read.mov("q1", CHAR[" "])
    for c in range(11):
        read.mov(f"q{c + 2}", f"wc{c}")
    read.add("qlen", "ilen", "k2")
    read.branch(first, "e", "lfirst", 1)
    read.later(tick)

    for c in range(12):
        first.mov(f"q{c}", f"q{c + 2}")
    first.sub("qlen", 2)
    first.mov("lfirst", 0)

    close.mov("q0", CHAR["]"])
    close.mov("qlen", 1)
    close.mov("lleft", -1)
    close.mov("list_busy", 0)
    close.jump(write)

    stop.mov("qlen", 0)
    stop.mov("lleft", -1)
    stop.mov("list_busy", 0)
    return entries + [start, tick, write, read, first, close, stop]


# every routine, in the order they're written
def build():
    build_helpers()
    routines = [gen_int(), gen_hex(), gen_float()] + gen_lists() + list(H.values())
    # last, so that the other formatters keep their IDs
    shared = len(H)
    build_f64_helpers()
    routines += [gen_f64()] + list(H.values())[shared:]
    build_fixed_helpers()
    return routines + [gen_fixed(), H["frac_digit"]]


# ---------------------------------------------------------------- writing strfmt.tasm

START_A, END_A = "    ; >>> gen_strfmt.py: aliases (generated, don't edit)", "    ; <<< gen_strfmt.py: aliases"
START_C, END_C = "; >>> gen_strfmt.py: format_int, format_hex, format_float (generated by scripts/gen_strfmt.py, don't edit)", \
    "; <<< gen_strfmt.py: format_int, format_hex, format_float"


def replace_region(text, start, end, body):
    i, j = text.index(start), text.index(end) + len(end)
    return text[:i] + start + "\n" + body + "\n" + end + text[j:]


def main():
    body = []
    for r in build():
        body += r.tasm() + [""]
    body.pop()
    # c8002.. is the output buffer (memory), mem_13bit uses 8193-8201: the rest are above that, where memory can't
    # reach them. Timers are far from the counters: a helper's remap moves every ID type.
    ids, timers = iter(range(8210, 8990)), iter(range(8990, 9000))
    aliases = [f"    alias list_busy, c{next(ids)}    ; 1 while format_vec or format_byteslice runs"]
    for name in NAMES:
        aliases.append(f"    alias {PREFIX}{name}, {'t' + str(next(timers)) if name.startswith('T_') else 'c' + str(next(ids))}")
    text = STRFMT.read_bytes().decode("utf-8").replace("\r\n", "\n")
    text = replace_region(text, START_A, END_A, "\n".join(aliases))
    text = replace_region(text, START_C, END_C, "\n".join(body))
    STRFMT.write_bytes(text.replace("\n", "\r\n").encode("utf-8"))
    print(f"wrote {STRFMT}: {len(body)} lines of code, {len(aliases)} aliases")


if __name__ == "__main__":
    main()
