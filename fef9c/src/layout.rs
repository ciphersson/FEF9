use std::fmt::Write;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StructRepr { Default, C, Packed }

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldType { Int { bits: u16, signed: bool }, F32, F64, Ptr }

impl FieldType {
    pub fn parse(name: &str) -> Option<Self> {
        match name { "f32" => return Some(Self::F32), "f64" => return Some(Self::F64), "ptr" => return Some(Self::Ptr), _ => {} }
        if let Some(rest) = name.strip_prefix('u') {
            let bits = rest.parse::<u16>().ok()?;
            if (1..=127).contains(&bits) { return Some(Self::Int { bits, signed: false }); }
        }
        if let Some(rest) = name.strip_prefix('i') {
            let bits = rest.parse::<u16>().ok()?;
            if (1..=127).contains(&bits) { return Some(Self::Int { bits, signed: true }); }
        }
        None
    }
    pub fn bit_width(&self) -> usize { match self { Self::Int { bits, .. } => *bits as usize, Self::F32 => 32, Self::F64 | Self::Ptr => 64 } }
    pub fn byte_size(&self) -> usize { (self.bit_width() + 7) / 8 }
    pub fn natural_align(&self) -> usize { match self.byte_size() { 0..=1 => 1, 2 => 2, 3..=4 => 4, _ => 8 } }
    pub fn to_llvm(&self) -> String { match self { Self::Int { bits, .. } => format!("i{}", bits), Self::F32 => "float".into(), Self::F64 => "double".into(), Self::Ptr => "ptr".into() } }
}

#[derive(Debug, Clone)]
pub struct StructField { pub name: String, pub ty: FieldType }

#[derive(Debug, Clone)]
pub struct ComputedField { pub name: String, pub ty: FieldType, pub bit_offset: usize }

#[derive(Debug, Clone)]
pub struct ComputedLayout { pub name: String, pub repr: StructRepr, pub total_bits: usize, pub total_bytes: usize, pub align_bytes: usize, pub fields: Vec<ComputedField> }

fn align_up(offset: usize, align: usize) -> usize { if align <= 1 { return offset; } let r = offset % align; if r == 0 { offset } else { offset + (align - r) } }

pub fn compute_struct_layout(name: &str, repr: StructRepr, raw_fields: &[StructField]) -> ComputedLayout {
    if repr == StructRepr::Packed {
        let mut cursor = 0;
        let fields = raw_fields.iter().map(|f| { let cf = ComputedField { name: f.name.clone(), ty: f.ty.clone(), bit_offset: cursor }; cursor += f.ty.bit_width(); cf }).collect();
        return ComputedLayout { name: name.into(), repr, total_bits: cursor, total_bytes: (cursor + 7) / 8, align_bytes: 1, fields };
    }
    let mut ordered = raw_fields.to_vec();
    if repr == StructRepr::Default { ordered.sort_by_key(|f| std::cmp::Reverse(f.ty.natural_align())); }
    let (mut cursor, mut max_align, mut fields) = (0, 1, Vec::new());
    for f in ordered {
        let a = f.ty.natural_align();
        max_align = max_align.max(a);
        cursor = align_up(cursor, a);
        fields.push(ComputedField { name: f.name, ty: f.ty.clone(), bit_offset: cursor * 8 });
        cursor += f.ty.byte_size();
    }
    let total = align_up(cursor, max_align);
    ComputedLayout { name: name.into(), repr, total_bits: total * 8, total_bytes: total, align_bytes: max_align, fields }
}

pub fn emit_llvm_struct(layout: &ComputedLayout) -> String {
    let mut out = String::new();
    let ft = layout.fields.iter().map(|f| f.ty.to_llvm()).collect::<Vec<_>>().join(", ");
    writeln!(out, "; Struct `{}` | repr={:?} | size={}B ({} bits) | align={}B", layout.name, layout.repr, layout.total_bytes, layout.total_bits, layout.align_bytes).unwrap();
    if layout.repr == StructRepr::Packed { writeln!(out, "%struct.{} = type <{{ {} }}>", layout.name, ft).unwrap(); }
    else { writeln!(out, "%struct.{} = type {{ {} }}", layout.name, ft).unwrap(); }
    out
}

pub fn emit_packed_getter(layout: &ComputedLayout, field_name: &str) -> Option<String> {
    if layout.repr != StructRepr::Packed { return None; }
    let f = layout.fields.iter().find(|x| x.name == field_name)?;
    let (bb, fb, shift) = ((layout.total_bytes * 8).max(8), f.ty.bit_width(), f.bit_offset);
    let mut out = String::new();
    writeln!(out, "define i{} @{}_get_{}(i{} %raw) nounwind {{", fb, layout.name, f.name, bb).unwrap();
    if shift > 0 { writeln!(out, "  %shifted = lshr i{} %raw, {}\n  %res = trunc i{} %shifted to i{}", bb, shift, bb, fb).unwrap(); }
    else { writeln!(out, "  %res = trunc i{} %raw to i{}", bb, fb).unwrap(); }
    writeln!(out, "  ret i{} %res\n}}", fb).unwrap();
    Some(out)
}
