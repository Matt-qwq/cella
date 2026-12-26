//! Formula syntax tree.

use std::sync::Arc;

use cella_core::{CellError, CellRef, MAX_COLS, MAX_ROWS, RangeRef};
use serde::{Deserialize, Serialize};

/// One end of a reference, with `$` anchors.
///
/// The coordinates are signed because one tree now serves every cell a formula was filled into
/// (a *shape*, see [`crate::shape`]): a **relative** part is then an offset from the formula's own
/// cell (negative = up/left), and an **absolute** part (a `$` part) stays the coordinate itself. An
/// absolute tree — what the parser produces for a cell — holds coordinates for both, exactly as
/// before.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Anchor {
    pub row: i32,
    pub col: i32,
    pub row_abs: bool,
    pub col_abs: bool,
}

/// The sizes formula byte accounting rests on (SHAPE-SHARING.md §1.1, pinned by S0). Every one of
/// them is the whole point of the shape work — `Expr` is dominated by its `Struct` variant — so a
/// layout change has to be re-measured there rather than silently absorbed here.
///
/// The numbers are the 64-bit target's, which is where the byte arithmetic was measured; the types
/// that hold a `String` or a `Vec` are smaller on a 32-bit target, so only the two that
/// hold no pointer are pinned everywhere.
const _: () = assert!(std::mem::size_of::<Anchor>() == 12);
const _: () = assert!(std::mem::size_of::<RefKind>() == 24);
#[cfg(target_pointer_width = "64")]
const _: () = assert!(std::mem::size_of::<SheetSel>() == 56);
#[cfg(target_pointer_width = "64")]
const _: () = assert!(std::mem::size_of::<StructRef>() == 96);
#[cfg(target_pointer_width = "64")]
const _: () = assert!(std::mem::size_of::<Reference>() == 80);
#[cfg(target_pointer_width = "64")]
const _: () = assert!(std::mem::size_of::<Expr>() == 96);

impl Anchor {
    /// An absolute anchor for `c` (the `$` flags as given): what a caller building a tree for a
    /// range it already has needs. `None` for a position outside any sheet this API can spell.
    pub fn at(c: CellRef, row_abs: bool, col_abs: bool) -> Option<Anchor> {
        Some(Anchor { row: i32::try_from(c.row).ok()?, col: i32::try_from(c.col).ok()?, row_abs, col_abs })
    }

    /// The cell this anchor names when it is read at `base`: for an absolute tree every part is a
    /// coordinate (and `base` is unused), for a shape a relative part is an offset from `base`.
    /// `None` when the result is off the sheet, which a shape's relative part can be.
    pub fn cell_at(&self, base: CellRef) -> Option<CellRef> {
        // The arithmetic goes through `i64` (see [`offset`]): a signed coordinate is input-derived
        // once a shape exists, so it is never allowed to wrap.
        let row = coord(self.row, self.row_abs, base.row, MAX_ROWS)?;
        let col = coord(self.col, self.col_abs, base.col, MAX_COLS)?;
        Some(CellRef::new(row, col))
    }

    /// The anchor as an absolute tree spells it when the formula lives at `base` — the inverse of
    /// [`Anchor::offset_from`], and what a shape resolves to. `None` when it lands off the sheet.
    pub fn resolved(&self, base: CellRef) -> Option<Anchor> {
        let c = self.cell_at(base)?;
        Some(Anchor { row: i32::try_from(c.row).ok()?, col: i32::try_from(c.col).ok()?, ..*self })
    }

    /// The anchor a shape stores for a formula living at `base`: the inverse of [`cell_at`].
    pub(crate) fn offset_from(&self, base: CellRef) -> Anchor {
        Anchor { row: offset(self.row, self.row_abs, base.row), col: offset(self.col, self.col_abs, base.col), ..*self }
    }
}

/// One coordinate of a reference read at `base` (0-based): an absolute part is the coordinate
/// itself, a relative one is an offset from `base`. `None` when the result is off the sheet.
fn coord(v: i32, abs: bool, base: u32, max: u32) -> Option<u32> {
    let n = if abs { i64::from(v) } else { i64::from(v) + i64::from(base) };
    let n = u32::try_from(n).ok()?;
    (n < max).then_some(n)
}

/// [`coord`] as the `i32` a whole-row or whole-column reference keeps (`3:5`, `A:C`).
pub(crate) fn line_at(v: i32, abs: bool, base: u32, max: u32) -> Option<i32> {
    i32::try_from(coord(v, abs, base, max)?).ok()
}

/// One coordinate of a shape read at `base`: an absolute part keeps the coordinate, a relative one
/// becomes its offset from `base` (the inverse of [`coord`]).
pub(crate) fn offset(v: i32, abs: bool, base: u32) -> i32 {
    if abs {
        return v;
    }
    // A tree the parser built never leaves the sheet, so the difference fits an `i32`; a tree from
    // elsewhere is still not allowed to wrap.
    let d = i64::from(v).saturating_sub(i64::from(base));
    i32::try_from(d).unwrap_or(if d < 0 { i32::MIN } else { i32::MAX })
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RefKind {
    Cell(Anchor),
    Range(Anchor, Anchor),
    /// Whole rows `3:5` (row, row abs, row, row abs) — signed as in [`Anchor`].
    Rows(i32, bool, i32, bool),
    /// Whole columns `A:C` (col, col abs, col, col abs).
    Cols(i32, bool, i32, bool),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SheetSel {
    /// Unqualified: the formula's own sheet.
    Current,
    Named(String),
    /// 3-D span `Sheet1:Sheet3`.
    Span(String, String),
    /// A reference into a linked workbook: `[1]SrcSheet!A1`, where `book` is the 1-based
    /// position in the workbook's `<externalReferences>`. The linked file is never opened;
    /// evaluation resolves the reference from the cached data read out of the file itself.
    External {
        book: u32,
        sheet: String,
    },
    /// A reference into a linked workbook named by file: `'[Book.xlsx]SrcSheet'!A1`. The
    /// book number is resolved when the formula evaluates (unique file-name match among
    /// the linked books); the linked file is never opened.
    ExternalName {
        file: String,
        sheet: String,
    },
}

impl SheetSel {
    /// `[12]Sheet` → `External { book: 12, sheet }`; anything else (no brackets, book 0, an
    /// empty sheet part) is an ordinary sheet name.
    pub fn from_external_name(name: &str) -> Option<SheetSel> {
        let rest = name.strip_prefix('[')?;
        let (digits, sheet) = rest.split_once(']')?;
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) || sheet.is_empty() {
            return None;
        }
        let book: u32 = digits.parse().ok()?;
        (book >= 1).then(|| SheetSel::External { book, sheet: sheet.to_string() })
    }

    /// `[Book.xlsx]Sheet` → `ExternalName { file: "Book.xlsx", sheet }` when the bracketed
    /// part is a file name rather than a book number. Digit-led names stay with
    /// [`SheetSel::from_external_name`]; anything without brackets is an ordinary sheet name.
    pub fn from_file_name(name: &str) -> Option<SheetSel> {
        let rest = name.strip_prefix('[')?;
        let (file, sheet) = rest.split_once(']')?;
        if file.is_empty() || file.bytes().all(|b| b.is_ascii_digit()) || sheet.is_empty() {
            return None;
        }
        Some(SheetSel::ExternalName { file: file.to_string(), sheet: sheet.to_string() })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Reference {
    pub sheet: SheetSel,
    pub kind: RefKind,
}

impl Reference {
    /// The reference an *absolute* tree spells (a parsed formula, a defined name, a chart anchor):
    /// every part is a coordinate, so reading the tree at A1 gives it back.
    pub fn range(&self) -> RangeRef {
        // An absolute tree is on the sheet by construction (the parser, the BIFF decoder and the
        // engine all keep 0..MAX), so this only stands in for a caller that read a shape as if it
        // were absolute. It answers the sheet's first cell rather than panicking.
        self.range_at(CellRef::new(0, 0)).unwrap_or_else(|| RangeRef::cell(CellRef::new(0, 0)))
    }

    /// The reference this formula reads when it lives at `base`. `None` when a relative part falls
    /// off the sheet: the caller renders `#REF!`, i.e. the shape does not fit there.
    pub fn range_at(&self, base: CellRef) -> Option<RangeRef> {
        match &self.kind {
            RefKind::Cell(a) => a.cell_at(base).map(RangeRef::cell),
            RefKind::Range(a, b) => Some(RangeRef::new(a.cell_at(base)?, b.cell_at(base)?)),
            RefKind::Rows(r0, a0, r1, a1) => {
                let (x, y) = (coord(*r0, *a0, base.row, MAX_ROWS)?, coord(*r1, *a1, base.row, MAX_ROWS)?);
                Some(RangeRef::rows(x.min(y), x.max(y)))
            }
            RefKind::Cols(c0, a0, c1, a1) => {
                let (x, y) = (coord(*c0, *a0, base.col, MAX_COLS)?, coord(*c1, *a1, base.col, MAX_COLS)?);
                Some(RangeRef::cols(x.min(y), x.max(y)))
            }
        }
    }

    /// The reference a shape stores for a formula living at `base`: the inverse of [`range_at`].
    pub(crate) fn offset_at(&self, base: CellRef) -> Reference {
        let kind = match &self.kind {
            RefKind::Cell(a) => RefKind::Cell(a.offset_from(base)),
            RefKind::Range(a, b) => RefKind::Range(a.offset_from(base), b.offset_from(base)),
            RefKind::Rows(r0, a0, r1, a1) => RefKind::Rows(offset(*r0, *a0, base.row), *a0, offset(*r1, *a1, base.row), *a1),
            RefKind::Cols(c0, a0, c1, a1) => RefKind::Cols(offset(*c0, *a0, base.col), *a0, offset(*c1, *a1, base.col), *a1),
        };
        Reference { sheet: self.sheet.clone(), kind }
    }
    pub fn sheet_name(&self) -> Option<&str> {
        match &self.sheet {
            SheetSel::Named(s) => Some(s),
            _ => None,
        }
    }
}

/// The reference a tree is nothing but, parentheses aside: `((Sheet!A1))` is a pure
/// reference, `=-Sheet!A1` and `Sheet!A1%` are not (their unary operators belong to the
/// result, so a saved whole-cell value must never stand in for the referenced cell).
pub fn pure_ref(e: &Expr) -> Option<&Reference> {
    let mut cur = e;
    loop {
        match cur {
            Expr::Paren(x) => cur = x,
            Expr::Ref(r) => return Some(r),
            _ => return None,
        }
    }
}

/// Whether the tree mentions an external reference anywhere (iterative walk; used at read
/// time to mark sheets whose formulas need offline external resolution).
pub fn has_external_ref(e: &Expr) -> bool {
    let mut stack: Vec<&Expr> = vec![e];
    while let Some(x) = stack.pop() {
        match x {
            Expr::Ref(r) if matches!(r.sheet, SheetSel::External { .. } | SheetSel::ExternalName { .. }) => return true,
            Expr::Paren(y) | Expr::Unary(_, y) => stack.push(y),
            Expr::Binary(_, a, b) => {
                stack.push(a);
                stack.push(b);
            }
            Expr::Call(_, args) | Expr::Invoke(_, args) => stack.extend(args.iter()),
            Expr::Array(rows) => stack.extend(rows.iter().flat_map(|row| row.iter())),
            _ => {}
        }
    }
    false
}

/// Structured reference `Table1[[#Headers],[Col1]:[Col3]]`, `[@Col]`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct StructRef {
    /// Empty for `[@Col]` inside the table itself.
    pub table: String,
    pub specifiers: Vec<StructItem>,
    pub col_start: Option<String>,
    pub col_end: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StructItem {
    All,
    Data,
    Headers,
    Totals,
    ThisRow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UnOp {
    Neg,
    Plus,
    Percent,
    /// Implicit intersection `@`.
    At,
    /// Spill range operator `A1#`: the whole spill range of the dynamic array anchored at the
    /// cell (`ANCHORARRAY` in files).
    Spill,
    /// Trim reference `A1.:E10` / `A1:.E10` / `A1.:.E10` around a range: the range without its
    /// blank leading, trailing or outer rows and columns (`TRIMRANGE` with both trim codes set).
    Trim(TrimMode),
}

/// Which blank edges a trim reference drops.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TrimMode {
    /// `.:` — leading blank rows and columns.
    Leading,
    /// `:.` — trailing blank rows and columns.
    Trailing,
    /// `.:.` — both.
    All,
}

impl TrimMode {
    pub fn symbol(self) -> &'static str {
        match self {
            TrimMode::Leading => ".:",
            TrimMode::Trailing => ":.",
            TrimMode::All => ".:.",
        }
    }
    /// The equivalent `TRIMRANGE` trim_rows / trim_cols code.
    pub fn code(self) -> u8 {
        match self {
            TrimMode::Leading => 1,
            TrimMode::Trailing => 2,
            TrimMode::All => 3,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Concat,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    /// `:` between two references.
    Range,
    /// `,` inside parentheses.
    Union,
    /// space between two references.
    Intersect,
}

impl BinOp {
    pub fn symbol(&self) -> &'static str {
        match self {
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::Pow => "^",
            BinOp::Concat => "&",
            BinOp::Eq => "=",
            BinOp::Ne => "<>",
            BinOp::Lt => "<",
            BinOp::Gt => ">",
            BinOp::Le => "<=",
            BinOp::Ge => ">=",
            BinOp::Range => ":",
            BinOp::Union => ",",
            BinOp::Intersect => " ",
        }
    }
    /// Binding power (higher binds tighter).
    pub fn precedence(&self) -> u8 {
        match self {
            BinOp::Range => 90,
            BinOp::Intersect => 85,
            BinOp::Union => 80,
            BinOp::Pow => 50,
            BinOp::Mul | BinOp::Div => 40,
            BinOp::Add | BinOp::Sub => 30,
            BinOp::Concat => 20,
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge => 10,
        }
    }
}

/// A formula's syntax tree.
///
/// A flat operator chain such as `=A1+A2+…` nests one [`Expr::Binary`] per operator on its
/// left, so a formula as long as Excel allows (8,192 characters) is about 4,000 levels deep.
/// `Clone`, `PartialEq`, [`Expr::walk`] and [`Expr::map`] therefore follow that left spine in a
/// loop and recurse only into right-hand operands and real nesting, which the parser bounds.
#[derive(Debug, Serialize, Deserialize)]
pub enum Expr {
    Number(f64),
    Text(Arc<str>),
    Bool(bool),
    Error(CellError),
    /// Array constant `{1,2;3,4}` (rows of literal expressions).
    Array(Vec<Vec<Expr>>),
    Ref(Reference),
    /// Defined name, table name or LET/LAMBDA parameter.
    Name(String),
    Struct(StructRef),
    Unary(UnOp, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    /// Function call; the name is upper-case without `_xlfn.`.
    Call(String, Vec<Expr>),
    /// Calling the result of an expression, e.g. `LAMBDA(x,x+1)(2)`.
    Invoke(Box<Expr>, Vec<Expr>),
    /// An omitted argument `F(1,,3)`.
    Missing,
    Paren(Box<Expr>),
}

impl Expr {
    /// Visits every node depth-first, parents before children, left to right.
    pub fn walk<'a>(&'a self, f: &mut dyn FnMut(&'a Expr)) {
        // An explicit stack: a long operator chain must not recurse once per operand.
        let mut pending = vec![self];
        while let Some(e) = pending.pop() {
            f(e);
            match e {
                Expr::Array(rows) => pending.extend(rows.iter().flatten().rev()),
                Expr::Unary(_, e) | Expr::Paren(e) => pending.push(e),
                Expr::Binary(_, a, b) => {
                    pending.push(b);
                    pending.push(a);
                }
                Expr::Call(_, args) => pending.extend(args.iter().rev()),
                Expr::Invoke(c, args) => {
                    pending.extend(args.iter().rev());
                    pending.push(c);
                }
                _ => {}
            }
        }
    }
    /// Rewrites every node bottom-up, children left to right before their parent.
    pub fn map(self, f: &mut dyn FnMut(Expr) -> Expr) -> Expr {
        // Unwind the left spine of a long operator chain into a list, then rebuild it from the
        // innermost operand outwards, in the order a recursive rewrite would visit the nodes.
        let mut spine = Vec::new();
        let mut node = self;
        while let Expr::Binary(op, a, b) = node {
            spine.push((op, b));
            node = *a;
        }
        let e = match node {
            Expr::Array(rows) => Expr::Array(rows.into_iter().map(|r| r.into_iter().map(|e| e.map(f)).collect()).collect()),
            Expr::Unary(op, e) => Expr::Unary(op, Box::new(e.map(f))),
            Expr::Paren(e) => Expr::Paren(Box::new(e.map(f))),
            Expr::Call(n, args) => Expr::Call(n, args.into_iter().map(|e| e.map(f)).collect()),
            Expr::Invoke(c, args) => Expr::Invoke(Box::new(c.map(f)), args.into_iter().map(|e| e.map(f)).collect()),
            other => other,
        };
        let mut acc = f(e);
        while let Some((op, b)) = spine.pop() {
            let b = b.map(f);
            acc = f(Expr::Binary(op, Box::new(acc), Box::new(b)));
        }
        acc
    }
    /// All references in the formula.
    pub fn references(&self) -> Vec<&Reference> {
        let mut v = Vec::new();
        self.walk(&mut |e| {
            if let Expr::Ref(r) = e {
                v.push(r);
            }
        });
        v
    }
    /// Function names used (upper-case).
    pub fn functions(&self) -> Vec<&str> {
        let mut v = Vec::new();
        self.walk(&mut |e| {
            if let Expr::Call(n, _) = e {
                v.push(n.as_str());
            }
        });
        v
    }
}

impl Clone for Expr {
    fn clone(&self) -> Self {
        // Copy the left spine of an operator chain in a loop (see [`Expr`]).
        let mut spine = Vec::new();
        let mut node = self;
        while let Expr::Binary(op, a, b) = node {
            spine.push((*op, b));
            node = a;
        }
        let mut acc = match node {
            Expr::Number(n) => Expr::Number(*n),
            Expr::Text(t) => Expr::Text(t.clone()),
            Expr::Bool(b) => Expr::Bool(*b),
            Expr::Error(e) => Expr::Error(*e),
            Expr::Array(rows) => Expr::Array(rows.clone()),
            Expr::Ref(r) => Expr::Ref(r.clone()),
            Expr::Name(n) => Expr::Name(n.clone()),
            Expr::Struct(s) => Expr::Struct(s.clone()),
            Expr::Unary(op, e) => Expr::Unary(*op, e.clone()),
            Expr::Binary(op, a, b) => Expr::Binary(*op, a.clone(), b.clone()),
            Expr::Call(n, args) => Expr::Call(n.clone(), args.clone()),
            Expr::Invoke(c, args) => Expr::Invoke(c.clone(), args.clone()),
            Expr::Missing => Expr::Missing,
            Expr::Paren(e) => Expr::Paren(e.clone()),
        };
        while let Some((op, b)) = spine.pop() {
            acc = Expr::Binary(op, Box::new(acc), b.clone());
        }
        acc
    }
}

impl PartialEq for Expr {
    fn eq(&self, other: &Self) -> bool {
        // Compare the left spines of operator chains in a loop (see [`Expr`]). The right-hand
        // operands are compared only once the whole spine matches, so a mismatch on the left
        // returns before any (possibly deep) right operand is walked.
        let (mut x, mut y) = (self, other);
        let mut right_operands = Vec::new();
        let equal = loop {
            match (x, y) {
                (Expr::Binary(o1, a1, b1), Expr::Binary(o2, a2, b2)) => {
                    if o1 != o2 {
                        return false;
                    }
                    right_operands.push((b1, b2));
                    x = a1;
                    y = a2;
                }
                (Expr::Number(a), Expr::Number(b)) => break a == b,
                (Expr::Text(a), Expr::Text(b)) => break a == b,
                (Expr::Bool(a), Expr::Bool(b)) => break a == b,
                (Expr::Error(a), Expr::Error(b)) => break a == b,
                (Expr::Array(a), Expr::Array(b)) => break a == b,
                (Expr::Ref(a), Expr::Ref(b)) => break a == b,
                (Expr::Name(a), Expr::Name(b)) => break a == b,
                (Expr::Struct(a), Expr::Struct(b)) => break a == b,
                (Expr::Unary(o1, a), Expr::Unary(o2, b)) => break o1 == o2 && a == b,
                (Expr::Call(n1, a), Expr::Call(n2, b)) => break n1 == n2 && a == b,
                (Expr::Invoke(c1, a), Expr::Invoke(c2, b)) => break c1 == c2 && a == b,
                (Expr::Missing, Expr::Missing) => break true,
                (Expr::Paren(a), Expr::Paren(b)) => break a == b,
                _ => break false,
            }
        };
        equal && right_operands.into_iter().rev().all(|(b1, b2)| b1 == b2)
    }
}

pub(crate) fn clamp_anchor(row: i64, col: i64) -> Option<(i32, i32)> {
    if (0..MAX_ROWS as i64).contains(&row) && (0..MAX_COLS as i64).contains(&col) {
        Some((i32::try_from(row).ok()?, i32::try_from(col).ok()?))
    } else {
        None
    }
}
