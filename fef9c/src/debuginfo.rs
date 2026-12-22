use std::collections::HashMap;
use std::fmt::Write;

use crate::{EnumDecl, StructDecl, TypeExpr};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DebugFormat {
    Dwarf,
    CodeView,
}

pub struct DebugInfoBuilder {
    next_id: usize,
    nodes: Vec<String>,
    format: DebugFormat,
    compile_unit_id: usize,
    file_id: usize,
    i64_type_id: usize,
    type_cache: HashMap<String, usize>,
}

fn escape_di_str(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn prim_size_align_bits(ty: &TypeExpr) -> (usize, usize) {
    match ty {
        TypeExpr::Bool | TypeExpr::I8 | TypeExpr::U8 => (8, 8),
        TypeExpr::I16 | TypeExpr::U16 => (16, 16),
        TypeExpr::I32 | TypeExpr::U32 | TypeExpr::F32 => (32, 32),
        TypeExpr::I64 | TypeExpr::U64 | TypeExpr::Isize | TypeExpr::Usize | TypeExpr::F64 => (64, 64),
        TypeExpr::I128 | TypeExpr::U128 => (128, 64),
        TypeExpr::BitInt { bits, .. } => {
            let b = (*bits as usize).max(1);
            let bytes = (b + 7) / 8;
            let sz = bytes * 8;
            let al = sz.min(64).next_power_of_two();
            (sz, al)
        }
        TypeExpr::Ptr(_) | TypeExpr::FnPtr { .. } => (64, 64),
        TypeExpr::StrSlice | TypeExpr::Slice { .. } => (128, 64),
        _ => (64, 64),
    }
}

impl DebugInfoBuilder {
    pub fn new(filename: &str, directory: &str, format: DebugFormat) -> Self {
        let mut b = Self {
            next_id: 0,
            nodes: Vec::new(),
            format,
            compile_unit_id: 0,
            file_id: 0,
            i64_type_id: 0,
            type_cache: HashMap::new(),
        };
        let fn_esc = escape_di_str(filename);
        let dir_esc = escape_di_str(directory);
        b.file_id = b.push_node(format!("!DIFile(filename: \"{}\", directory: \"{}\")", fn_esc, dir_esc));
        let empty = b.push_node("!{}".into());
        let producer = format!("fef9c {}", env!("CARGO_PKG_VERSION"));
        b.compile_unit_id = b.push_node(format!(
            "distinct !DICompileUnit(language: DW_LANG_C, file: !{}, producer: \"{}\", isOptimized: false, runtimeVersion: 0, emissionKind: FullDebug, enums: !{})",
            b.file_id, producer, empty
        ));
        b.i64_type_id = b.push_node("!DIBasicType(name: \"i64\", size: 64, encoding: DW_ATE_signed)".into());
        b.type_cache.insert("i64".into(), b.i64_type_id);
        b
    }

    pub fn format(&self) -> DebugFormat {
        self.format
    }

    pub fn i64_type_id(&self) -> usize {
        self.i64_type_id
    }

    fn push_node(&mut self, body: String) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        self.nodes.push(format!("!{} = {}", id, body));
        id
    }

    fn basic_type(&mut self, name: &str, size_bits: usize, encoding: &str) -> usize {
        if let Some(&id) = self.type_cache.get(name) {
            return id;
        }
        let id = self.push_node(format!(
            "!DIBasicType(name: \"{}\", size: {}, encoding: {})",
            name, size_bits, encoding
        ));
        self.type_cache.insert(name.to_string(), id);
        id
    }

    pub fn di_type_for(
        &mut self,
        ty: &TypeExpr,
        structs: &HashMap<String, StructDecl>,
        tagged_enums: &HashMap<String, EnumDecl>,
    ) -> Option<usize> {
        self.di_type_inner(ty, structs, tagged_enums, 0)
    }

    fn di_type_inner(
        &mut self,
        ty: &TypeExpr,
        structs: &HashMap<String, StructDecl>,
        tagged_enums: &HashMap<String, EnumDecl>,
        depth: usize,
    ) -> Option<usize> {
        if depth > 6 {
            return Some(self.i64_type_id);
        }
        match ty {
            TypeExpr::Void => None,
            TypeExpr::Bool => Some(self.basic_type("bool", 8, "DW_ATE_boolean")),
            TypeExpr::I8 => Some(self.basic_type("i8", 8, "DW_ATE_signed")),
            TypeExpr::I16 => Some(self.basic_type("i16", 16, "DW_ATE_signed")),
            TypeExpr::I32 => Some(self.basic_type("i32", 32, "DW_ATE_signed")),
            TypeExpr::I64 => Some(self.i64_type_id),
            TypeExpr::I128 => Some(self.basic_type("i128", 128, "DW_ATE_signed")),
            TypeExpr::Isize => Some(self.basic_type("isize", 64, "DW_ATE_signed")),
            TypeExpr::U8 => Some(self.basic_type("u8", 8, "DW_ATE_unsigned")),
            TypeExpr::U16 => Some(self.basic_type("u16", 16, "DW_ATE_unsigned")),
            TypeExpr::U32 => Some(self.basic_type("u32", 32, "DW_ATE_unsigned")),
            TypeExpr::U64 => Some(self.basic_type("u64", 64, "DW_ATE_unsigned")),
            TypeExpr::U128 => Some(self.basic_type("u128", 128, "DW_ATE_unsigned")),
            TypeExpr::Usize => Some(self.basic_type("usize", 64, "DW_ATE_unsigned")),
            TypeExpr::F32 => Some(self.basic_type("f32", 32, "DW_ATE_float")),
            TypeExpr::F64 => Some(self.basic_type("f64", 64, "DW_ATE_float")),
            TypeExpr::BitInt { bits, signed } => {
                let b = (*bits as usize).max(1);
                let sz = ((b + 7) / 8) * 8;
                let nm = format!("{}{}", if *signed { "i" } else { "u" }, b);
                let enc = if *signed { "DW_ATE_signed" } else { "DW_ATE_unsigned" };
                Some(self.basic_type(&nm, sz, enc))
            }
            TypeExpr::Ptr(inner) => {
                let key = format!("*{}", inner.to_fef9());
                if let Some(&id) = self.type_cache.get(&key) {
                    return Some(id);
                }
                let base_str = match self.di_type_inner(inner, structs, tagged_enums, depth + 1) {
                    Some(bid) => format!("!{}", bid),
                    None => "null".to_string(),
                };
                let id = self.push_node(format!(
                    "!DIDerivedType(tag: DW_TAG_pointer_type, baseType: {}, size: 64)",
                    base_str
                ));
                self.type_cache.insert(key, id);
                Some(id)
            }
            TypeExpr::FnPtr { .. } => {
                let key = "fn_ptr".to_string();
                if let Some(&id) = self.type_cache.get(&key) {
                    return Some(id);
                }
                let id = self.push_node("!DIDerivedType(tag: DW_TAG_pointer_type, baseType: null, size: 64)".into());
                self.type_cache.insert(key, id);
                Some(id)
            }
            TypeExpr::StrSlice => {
                let key = "&str".to_string();
                if let Some(&id) = self.type_cache.get(&key) {
                    return Some(id);
                }
                let u8_id = self.basic_type("u8", 8, "DW_ATE_unsigned");
                let u8_ptr = self.push_node(format!(
                    "!DIDerivedType(tag: DW_TAG_pointer_type, baseType: !{}, size: 64)",
                    u8_id
                ));
                let m_ptr = self.push_node(format!(
                    "!DIDerivedType(tag: DW_TAG_member, name: \"ptr\", scope: !{}, file: !{}, line: 1, baseType: !{}, size: 64)",
                    self.file_id, self.file_id, u8_ptr
                ));
                let m_len = self.push_node(format!(
                    "!DIDerivedType(tag: DW_TAG_member, name: \"len\", scope: !{}, file: !{}, line: 1, baseType: !{}, size: 64, offset: 64)",
                    self.file_id, self.file_id, self.i64_type_id
                ));
                let elems = self.push_node(format!("!{{!{}, !{}}}", m_ptr, m_len));
                let id = self.push_node(format!(
                    "!DICompositeType(tag: DW_TAG_structure_type, name: \"&str\", file: !{}, line: 1, size: 128, align: 64, elements: !{})",
                    self.file_id, elems
                ));
                self.type_cache.insert(key, id);
                Some(id)
            }
            TypeExpr::Slice { elem, .. } => {
                let key = format!("&[{}]", elem.to_fef9());
                if let Some(&id) = self.type_cache.get(&key) {
                    return Some(id);
                }
                let e_di = self.di_type_inner(elem, structs, tagged_enums, depth + 1).unwrap_or(self.i64_type_id);
                let e_ptr = self.push_node(format!(
                    "!DIDerivedType(tag: DW_TAG_pointer_type, baseType: !{}, size: 64)",
                    e_di
                ));
                let m_ptr = self.push_node(format!(
                    "!DIDerivedType(tag: DW_TAG_member, name: \"ptr\", scope: !{}, file: !{}, line: 1, baseType: !{}, size: 64)",
                    self.file_id, self.file_id, e_ptr
                ));
                let m_len = self.push_node(format!(
                    "!DIDerivedType(tag: DW_TAG_member, name: \"len\", scope: !{}, file: !{}, line: 1, baseType: !{}, size: 64, offset: 64)",
                    self.file_id, self.file_id, self.i64_type_id
                ));
                let elems = self.push_node(format!("!{{!{}, !{}}}", m_ptr, m_len));
                let id = self.push_node(format!(
                    "!DICompositeType(tag: DW_TAG_structure_type, name: \"{}\", file: !{}, line: 1, size: 128, align: 64, elements: !{})",
                    escape_di_str(&key), self.file_id, elems
                ));
                self.type_cache.insert(key, id);
                Some(id)
            }
            TypeExpr::Array { elem, len, .. } => {
                let key = format!("{}[{}]", elem.to_fef9(), len);
                if let Some(&id) = self.type_cache.get(&key) {
                    return Some(id);
                }
                let e_di = self.di_type_inner(elem, structs, tagged_enums, depth + 1).unwrap_or(self.i64_type_id);
                let (ebits, _) = self.type_size_align_bits(elem, structs, tagged_enums, depth + 1);
                let sub = self.push_node(format!("!DISubrange(count: {})", len));
                let elems = self.push_node(format!("!{{!{}}}", sub));
                let id = self.push_node(format!(
                    "!DICompositeType(tag: DW_TAG_array_type, baseType: !{}, size: {}, elements: !{})",
                    e_di, ebits.saturating_mul(*len), elems
                ));
                self.type_cache.insert(key, id);
                Some(id)
            }
            TypeExpr::Matrix { elem, rows, cols, .. } => {
                let count = rows.saturating_mul(*cols);
                let key = format!("{}[{},{}]", elem.to_fef9(), rows, cols);
                if let Some(&id) = self.type_cache.get(&key) {
                    return Some(id);
                }
                let e_di = self.di_type_inner(elem, structs, tagged_enums, depth + 1).unwrap_or(self.i64_type_id);
                let (ebits, _) = self.type_size_align_bits(elem, structs, tagged_enums, depth + 1);
                let sub = self.push_node(format!("!DISubrange(count: {})", count));
                let elems = self.push_node(format!("!{{!{}}}", sub));
                let id = self.push_node(format!(
                    "!DICompositeType(tag: DW_TAG_array_type, baseType: !{}, size: {}, elements: !{})",
                    e_di, ebits.saturating_mul(count), elems
                ));
                self.type_cache.insert(key, id);
                Some(id)
            }
            TypeExpr::Named(name) => {
                if let Some(&id) = self.type_cache.get(name) {
                    return Some(id);
                }
                if let Some(st) = structs.get(name) {
                    // Guard against self-referential struct cycles
                    let placeholder = self.push_node(format!(
                        "!DICompositeType(tag: DW_TAG_structure_type, name: \"{}\", file: !{}, line: 1, flags: DIFlagFwdDecl)",
                        escape_di_str(name), self.file_id
                    ));
                    self.type_cache.insert(name.clone(), placeholder);

                    let mut member_ids = Vec::new();
                    let mut off_bits = 0usize;
                    let mut max_align_bits = 8usize;
                    for f in &st.fields {
                        let f_di = self.di_type_inner(&f.ty, structs, tagged_enums, depth + 1).unwrap_or(self.i64_type_id);
                        let (fbits, falign) = self.type_size_align_bits(&f.ty, structs, tagged_enums, depth + 1);
                        let eff_align = if st.is_packed { 8 } else { falign.max(8) };
                        if off_bits % eff_align != 0 {
                            off_bits += eff_align - (off_bits % eff_align);
                        }
                        max_align_bits = max_align_bits.max(eff_align);
                        let mid = self.push_node(format!(
                            "!DIDerivedType(tag: DW_TAG_member, name: \"{}\", scope: !{}, file: !{}, line: 1, baseType: !{}, size: {}, offset: {})",
                            escape_di_str(&f.name), self.file_id, self.file_id, f_di, fbits, off_bits
                        ));
                        member_ids.push(format!("!{}", mid));
                        off_bits += fbits;
                    }
                    if !st.is_packed && off_bits % max_align_bits != 0 {
                        off_bits += max_align_bits - (off_bits % max_align_bits);
                    }
                    let elems = self.push_node(format!("!{{{}}}", member_ids.join(", ")));
                    let id = self.push_node(format!(
                        "!DICompositeType(tag: DW_TAG_structure_type, name: \"{}\", file: !{}, line: 1, size: {}, align: {}, elements: !{})",
                        escape_di_str(name), self.file_id, off_bits.max(8), max_align_bits, elems
                    ));
                    self.type_cache.insert(name.clone(), id);
                    return Some(id);
                }
                if let Some(en) = tagged_enums.get(name) {
                    let mut max_payload_bytes = 8usize;
                    for v in &en.variants {
                        let pbytes = match &v.payload {
                            crate::VariantPayload::Unit => 0,
                            crate::VariantPayload::Tuple(ts) => ts.iter().map(|t| {
                                let (bits, _) = self.type_size_align_bits(t, structs, tagged_enums, depth + 1);
                                ((bits + 7) / 8).max(8)
                            }).sum(),
                            crate::VariantPayload::Struct(fs) => fs.iter().map(|f| {
                                let (bits, _) = self.type_size_align_bits(&f.ty, structs, tagged_enums, depth + 1);
                                ((bits + 7) / 8).max(8)
                            }).sum(),
                        };
                        max_payload_bytes = max_payload_bytes.max(pbytes);
                    }
                    let u8_id = self.basic_type("u8", 8, "DW_ATE_unsigned");
                    let sub = self.push_node(format!("!DISubrange(count: {})", max_payload_bytes));
                    let arr_elems = self.push_node(format!("!{{!{}}}", sub));
                    let payload_arr = self.push_node(format!(
                        "!DICompositeType(tag: DW_TAG_array_type, baseType: !{}, size: {}, elements: !{})",
                        u8_id, max_payload_bytes * 8, arr_elems
                    ));
                    let m_tag = self.push_node(format!(
                        "!DIDerivedType(tag: DW_TAG_member, name: \"tag\", scope: !{}, file: !{}, line: 1, baseType: !{}, size: 64)",
                        self.file_id, self.file_id, self.i64_type_id
                    ));
                    let m_pay = self.push_node(format!(
                        "!DIDerivedType(tag: DW_TAG_member, name: \"payload\", scope: !{}, file: !{}, line: 1, baseType: !{}, size: {}, offset: 64)",
                        self.file_id, self.file_id, payload_arr, max_payload_bytes * 8
                    ));
                    let elems = self.push_node(format!("!{{!{}, !{}}}", m_tag, m_pay));
                    let total_bits = 64 + max_payload_bytes * 8;
                    let id = self.push_node(format!(
                        "!DICompositeType(tag: DW_TAG_structure_type, name: \"{}\", file: !{}, line: 1, size: {}, align: 64, elements: !{})",
                        escape_di_str(name), self.file_id, total_bits, elems
                    ));
                    self.type_cache.insert(name.clone(), id);
                    return Some(id);
                }
                Some(self.i64_type_id)
            }
            _ => Some(self.i64_type_id),
        }
    }

    fn type_size_align_bits(
        &self,
        ty: &TypeExpr,
        structs: &HashMap<String, StructDecl>,
        tagged_enums: &HashMap<String, EnumDecl>,
        depth: usize,
    ) -> (usize, usize) {
        if depth > 6 {
            return (64, 64);
        }
        match ty {
            TypeExpr::Array { elem, len, .. } => {
                let (eb, ea) = self.type_size_align_bits(elem, structs, tagged_enums, depth + 1);
                (eb.saturating_mul(*len), ea)
            }
            TypeExpr::Matrix { elem, rows, cols, .. } => {
                let (eb, ea) = self.type_size_align_bits(elem, structs, tagged_enums, depth + 1);
                (eb.saturating_mul(rows.saturating_mul(*cols)), ea)
            }
            TypeExpr::Named(name) => {
                if let Some(st) = structs.get(name) {
                    let mut off = 0usize;
                    let mut max_a = 8usize;
                    for f in &st.fields {
                        let (fb, fa) = self.type_size_align_bits(&f.ty, structs, tagged_enums, depth + 1);
                        let ea = if st.is_packed { 8 } else { fa.max(8) };
                        if off % ea != 0 {
                            off += ea - (off % ea);
                        }
                        max_a = max_a.max(ea);
                        off += fb;
                    }
                    if !st.is_packed && off % max_a != 0 {
                        off += max_a - (off % max_a);
                    }
                    (off.max(8), max_a)
                } else if tagged_enums.contains_key(name) {
                    (128, 64)
                } else {
                    (64, 64)
                }
            }
            _ => prim_size_align_bits(ty),
        }
    }

    pub fn create_subprogram(&mut self, fn_name: &str, line: usize, params: usize) -> usize {
        let param_tys = vec![Some(self.i64_type_id); params];
        self.create_subprogram_typed(fn_name, line, Some(self.i64_type_id), &param_tys)
    }

    pub fn create_subprogram_typed(
        &mut self,
        fn_name: &str,
        line: usize,
        ret_ty: Option<usize>,
        param_tys: &[Option<usize>],
    ) -> usize {
        let mut sig = Vec::with_capacity(param_tys.len() + 1);
        sig.push(ret_ty.map(|id| format!("!{}", id)).unwrap_or_else(|| "null".into()));
        for p in param_tys {
            sig.push(p.map(|id| format!("!{}", id)).unwrap_or_else(|| "null".into()));
        }
        let tup = self.push_node(format!("!{{{}}}", sig.join(", ")));
        let ty = self.push_node(format!("!DISubroutineType(types: !{})", tup));
        let line_eff = line.max(1);
        self.push_node(format!(
            "distinct !DISubprogram(name: \"{n}\", linkageName: \"{n}\", scope: !{f}, file: !{f}, line: {l}, type: !{ty}, scopeLine: {l}, spFlags: DISPFlagDefinition, unit: !{cu})",
            n = escape_di_str(fn_name),
            f = self.file_id,
            l = line_eff,
            ty = ty,
            cu = self.compile_unit_id
        ))
    }

    pub fn create_lexical_block(&mut self, parent_scope: usize, line: usize, col: usize) -> usize {
        self.push_node(format!(
            "distinct !DILexicalBlock(scope: !{}, file: !{}, line: {}, column: {})",
            parent_scope,
            self.file_id,
            line.max(1),
            col.max(1)
        ))
    }

    pub fn create_location(&mut self, line: usize, col: usize, scope: usize) -> usize {
        self.push_node(format!(
            "!DILocation(line: {}, column: {}, scope: !{})",
            line.max(1),
            col.max(1),
            scope
        ))
    }

    pub fn create_local_var(&mut self, name: &str, line: usize, scope: usize) -> usize {
        self.create_local_var_typed(name, line, scope, self.i64_type_id)
    }

    pub fn create_local_var_typed(
        &mut self,
        name: &str,
        line: usize,
        scope: usize,
        di_type: usize,
    ) -> usize {
        self.push_node(format!(
            "!DILocalVariable(name: \"{}\", scope: !{}, file: !{}, line: {}, type: !{})",
            escape_di_str(name),
            scope,
            self.file_id,
            line.max(1),
            di_type
        ))
    }

    pub fn create_param_var(
        &mut self,
        name: &str,
        arg_index_1based: usize,
        line: usize,
        scope: usize,
        di_type: usize,
    ) -> usize {
        self.push_node(format!(
            "!DILocalVariable(name: \"{}\", arg: {}, scope: !{}, file: !{}, line: {}, type: !{})",
            escape_di_str(name),
            arg_index_1based.max(1),
            scope,
            self.file_id,
            line.max(1),
            di_type
        ))
    }

    pub fn emit_trailer(&self) -> String {
        let mut out = String::new();
        writeln!(out, "\n; ---- Debug Info Metadata (fef9c {}) ----", env!("CARGO_PKG_VERSION")).unwrap();
        writeln!(out, "!llvm.dbg.cu = !{{!{}}}", self.compile_unit_id).unwrap();
        let vf = self.next_id;
        let fmt_flag = self.next_id + 1;
        writeln!(out, "!llvm.module.flags = !{{!{}, !{}}}", vf, fmt_flag).unwrap();
        for n in &self.nodes {
            writeln!(out, "{}", n).unwrap();
        }
        writeln!(out, "!{} = !{{i32 2, !\"Debug Info Version\", i32 3}}", vf).unwrap();
        match self.format {
            DebugFormat::CodeView => {
                writeln!(out, "!{} = !{{i32 2, !\"CodeView\", i32 1}}", fmt_flag).unwrap();
            }
            DebugFormat::Dwarf => {
                writeln!(out, "!{} = !{{i32 2, !\"Dwarf Version\", i32 5}}", fmt_flag).unwrap();
            }
        }
        out
    }
}
