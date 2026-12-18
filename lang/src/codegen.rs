//! Gerador de código: transforma a árvore verificada em LLVM IR (texto).
//! O clang/LLVM depois otimiza e gera o binário nativo.
//!
//! Estratégia simples e robusta: cada variável vira um `alloca` no começo da
//! função; o otimizador do LLVM (mem2reg) promove tudo para registradores.

use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use crate::adianta;
use crate::ast::*;
use crate::checker::{Checked, MAIN};
use crate::intercala;
use crate::ponteiros;
use crate::rapido::{self, Indice, Plano};

/// `files`: o nome de cada arquivo do programa, para os erros em tempo de
/// execução dizerem onde aconteceram (veja loader.rs).
pub fn generate(prog: &Program, checked: &Checked, files: &[String]) -> String {
    let mut g = Gen {
        checked,
        out: String::new(),
        strings: Vec::new(),
        tmp: 0,
        label: 0,
        cur_block: String::new(),
        terminated: false,
        vars: HashMap::new(),
        loops: Vec::new(),
        ret_ty: Type::Unit,
        is_main: false,
        self_call: None,
        printers: HashSet::new(),
        printer_code: String::new(),
        pure: crate::pure::pure_functions(checked),
        rapido: None,
        ponteiros: None,
        contadores_seguros: Vec::new(),
        entrada_pos: 0,
        n_extra: 0,
        divisao_exata: None,
    };
    let mut body = String::new();
    for f in &checked.fns {
        g.function(f);
        body.push_str(&std::mem::take(&mut g.out));
    }
    g.main_function(&prog.main);
    body.push_str(&std::mem::take(&mut g.out));

    let mut ir = String::new();
    ir.push_str("; gerado pelo compilador Nyx v0\n\n");
    for (i, s) in g.strings.iter().enumerate() {
        let (lit, len) = encode_string(s);
        let _ = writeln!(
            ir,
            "@.str.{} = private unnamed_addr constant [{} x i8] c\"{}\"",
            i, len, lit
        );
    }
    // Nomes dos arquivos: o runtime usa para mostrar onde foi um erro.
    let mut names = Vec::new();
    for (k, f) in files.iter().enumerate() {
        let (lit, len) = encode_string(f);
        let _ = writeln!(
            ir,
            "@.arquivo.{} = private unnamed_addr constant [{} x i8] c\"{}\"",
            k, len, lit
        );
        names.push(format!("ptr @.arquivo.{}", k));
    }
    let _ = writeln!(
        ir,
        "@nyx_arquivos = constant [{} x ptr] [{}]",
        files.len(),
        names.join(", ")
    );
    ir.push_str(RUNTIME_DECLS);
    // Cada struct vira um tipo do LLVM com os campos em ordem.
    for s in &checked.structs {
        let fields: Vec<&str> = s.fields.iter().map(|(_, t)| llty(t)).collect();
        let _ = writeln!(
            ir,
            "{} = type {{ {} }}",
            struct_ty(&s.name),
            fields.join(", ")
        );
    }
    // Cada variante de enum: a etiqueta (qual variante é) e os campos dela.
    // Variantes sem campos são uma constante só, que todos compartilham.
    for en in &checked.enums {
        for (k, (v, fields)) in en.variants.iter().enumerate() {
            let mut tys = vec!["i64"];
            tys.extend(fields.iter().map(|(_, t)| llty(t)));
            let _ = writeln!(
                ir,
                "{} = type {{ {} }}",
                variant_ty(&en.name, v),
                tys.join(", ")
            );
            if fields.is_empty() {
                let _ = writeln!(
                    ir,
                    "{} = private unnamed_addr constant {} {{ i64 {} }}",
                    variant_const(&en.name, v),
                    variant_ty(&en.name, v),
                    k
                );
            }
        }
    }
    ir.push_str(HELPERS);
    ir.push_str(&g.printer_code);
    ir.push('\n');
    ir.push_str(&body);
    ir.push_str(TBAA);
    ir
}

/// Marcas de memória (TBAA, "type-based alias analysis"). Cada leitura ou
/// escrita marcada diz ao LLVM de que pedaço de memória ela é. Duas marcas
/// diferentes nunca são a mesma memória: gravar um item de lista não muda o
/// tamanho da lista, então o LLVM não precisa ler o tamanho de novo a cada
/// volta de um laço. O C não sabe disso (um ponteiro pode apontar para
/// qualquer coisa); a Nyx sabe, porque cada lista, item e campo tem o seu
/// lugar separado.
///
/// Regra de segurança: uma marca só vai num acesso que é, com certeza,
/// àquela memória. Um acesso sem marca pode ser a qualquer memória (o LLVM
/// supõe o pior), então faltar marca só deixa mais lento, nunca errado.
const TB_DADOS: &str = ", !tbaa !9001"; // cabeçalho da lista: endereço dos itens
const TB_TAM: &str = ", !tbaa !9002"; // cabeçalho da lista: quantos itens tem
/// Para ler o tamanho: além da marca, a faixa [0, 2^56] que o runtime garante
/// (LISTA_MAX em nyx_rt.c). Com ela o LLVM sabe que i + 1 não estoura depois
/// de um lista[i] que deu certo.
const TB_TAM_LE: &str = ", !tbaa !9002, !range !9102";
const TB_ITEM: &str = ", !tbaa !9004"; // um item de lista
const TB_CAMPO: &str = ", !tbaa !9005"; // um campo de struct

const TBAA: &str = "
!9000 = !{!\"Nyx\"}
!9010 = !{!\"lista.dados\", !9000, i64 0}
!9011 = !{!\"lista.tamanho\", !9000, i64 0}
!9012 = !{!\"lista.capacidade\", !9000, i64 0}
!9013 = !{!\"lista.item\", !9000, i64 0}
!9014 = !{!\"struct.campo\", !9000, i64 0}
!9001 = !{!9010, !9010, i64 0}
!9002 = !{!9011, !9011, i64 0}
!9003 = !{!9012, !9012, i64 0}
!9004 = !{!9013, !9013, i64 0}
!9005 = !{!9014, !9014, i64 0}
!9101 = !{i8 0, i8 2}
!9102 = !{i64 0, i64 72057594037927937}
!9103 = !{!\"branch_weights\", i32 2000, i32 1}
";

const RUNTIME_DECLS: &str = "
; Um texto: endereço dos bytes (UTF-8, sem \\0 no fim) e tamanho em bytes.
%nyx.str = type { ptr, i64 }
; Uma lista é um ptr para isto: itens lado a lado, quantos tem, quantos cabem.
%nyx.list = type { ptr, i64, i64 }

declare void @nyx_print_i64(i64)
declare void @nyx_print_f64(double)
declare void @nyx_print_bool(i1 zeroext)
declare void @nyx_print_str(ptr, i64)
declare void @nyx_print_sep()
declare void @nyx_print_end()
declare void @nyx_str_from_i64(i64, ptr)
declare void @nyx_str_from_f64(double, ptr)
declare void @nyx_str_from_bool(i1 zeroext, ptr)
declare i64 @nyx_str_to_i64(ptr, i64, i64)
declare double @nyx_str_to_f64(ptr, i64, i64)
declare i64 @nyx_ord(ptr, i64, i64)
declare void @nyx_chr(i64, i64, ptr)
; chr() de 0 a 127: cada byte é ele mesmo (veja \"chr\" em builtin)
declare void @nyx_erro_indice(i64, i64, i64) noreturn cold
declare void @nyx_erro_indice_lista(i64, i64, i64) noreturn cold
declare void @nyx_erro_pop_vazia(i64) noreturn cold
declare void @nyx_erro_range_passo(i64) noreturn cold
; As funções de erro das contas encerram o programa e nunca voltam. Para o
; código gerado elas não mexem em memória nenhuma (memory(none)): assim uma
; função que só faz contas continua pura para o LLVM, que pode juntar
; chamadas repetidas a ela (fib(n-2) calculado uma vez só). A conferência
; continua acontecendo; o que muda é só o que o otimizador pode supor.
declare void @nyx_erro_estouro(i64) noreturn cold nounwind memory(none)
declare void @nyx_erro_divisao_zero(i64) noreturn cold nounwind memory(none)
declare void @nyx_erro_deslocamento(i64, i64) noreturn cold nounwind memory(none)
declare void @nyx_erro_float_int(double, i64) noreturn cold nounwind memory(none)
; As listas que o runtime cria nunca são nulas e sempre têm o cabeçalho
; inteiro (24 bytes): o LLVM pode ler o tamanho delas antes de um laço.
declare noalias nonnull align 8 dereferenceable(24) ptr @nyx_list_new(i64, i64)
declare void @nyx_list_grow(ptr, i64) cold
declare zeroext i1 @nyx_list_reserva(ptr, i64, i64)
declare void @nyx_print_abre()
declare void @nyx_print_fecha()
declare void @nyx_print_virgula()
declare void @nyx_print_repr_str(ptr, i64)
declare void @nyx_init(i32, ptr)
declare nonnull align 8 dereferenceable(24) ptr @nyx_args()
declare void @nyx_read_file(ptr, i64, i64, ptr)
declare void @nyx_write_file(ptr, i64, ptr, i64, i64)
declare void @nyx_exit(i64) noreturn
declare i64 @nyx_run(ptr, i64, i64)
declare void @nyx_print_abre_chave()
declare void @nyx_print_fecha_chave()
declare void @nyx_print_dois_pontos()
declare ptr @nyx_dict_new(i64, i64)
declare ptr @nyx_dict_put_int(ptr, i64)
declare ptr @nyx_dict_put_str(ptr, ptr, i64)
declare ptr @nyx_dict_find_int(ptr, i64)
declare ptr @nyx_dict_find_str(ptr, ptr, i64)
declare ptr @nyx_dict_get_int(ptr, i64, i64)
declare ptr @nyx_dict_get_str(ptr, ptr, i64, i64)
declare ptr @nyx_dict_key_at(ptr, i64)
declare ptr @nyx_dict_value_at(ptr, i64)
declare noalias nonnull align 8 dereferenceable(24) ptr @nyx_dict_keys(ptr)
declare noalias nonnull align 8 dereferenceable(24) ptr @nyx_dict_values(ptr)
declare zeroext i1 @nyx_str_contains(ptr, i64, ptr, i64)
declare ptr @nyx_aloca(i64)
declare nonnull ptr @nyx_str_junta(ptr, i64, ptr, i64)
declare i32 @memcmp(ptr, ptr, i64)
declare void @llvm.memcpy.p0.p0.i64(ptr, ptr, i64, i1)
; Distâncias, em voltas, do prefetch dos dicionários (veja adianta.rs e
; Gen::adianta): a entrada da chave de daqui a 20 voltas, o lugar da de
; daqui a 40. Medidas em bench/dict_int: de 16/32 a 32/64 dá quase o mesmo.
; Não são internal nem constant: o LLVM não pode saber que nunca mudam.
@nyx_adianta_perto = global i64 20
@nyx_adianta_longe = global i64 40
@nyx_chave0 = external global i64
@nyx_chave1 = external global i64
declare void @llvm.prefetch.p0(ptr, i32, i32, i32)
declare i64 @llvm.smax.i64(i64, i64)
declare i64 @llvm.smin.i64(i64, i64)
declare double @llvm.pow.f64(double, double)
declare double @llvm.floor.f64(double)
declare double @llvm.sqrt.f64(double)
declare double @llvm.fmuladd.f64(double, double, double)
declare { i64, i1 } @llvm.sadd.with.overflow.i64(i64, i64)
declare { i64, i1 } @llvm.ssub.with.overflow.i64(i64, i64)
declare { i64, i1 } @llvm.smul.with.overflow.i64(i64, i64)
";

/// Funções auxiliares dos operadores que não viram uma instrução só.
/// São `internal`: o LLVM cola o corpo delas onde forem usadas e apaga as que
/// não forem usadas.
const HELPERS: &str = r#"
; Um texto tem duas formas (veja o começo de runtime/nyx_rt.c):
; - curta, de 1 a 8 bytes: os bytes no lugar do endereço (o byte i nos bits
;   8i a 8i+7, zeros depois do fim) e o tamanho com o bit de cima ligado;
; - longa, o vazio e os de mais de 8 bytes: { endereço, tamanho }.
; Todo texto de 1 a 8 bytes está sempre na forma curta.

; Os bytes de s: na forma longa, o próprio endereço; na curta, buf (8 bytes
; de quem chama), com os bytes copiados. Quem chama declara buf como alloca
; no começo da própria função: colada (inline), ela sobe para o começo de
; quem chamou, e a pilha não cresce dentro de um laço.
define internal ptr @nyx_texto_abre(%nyx.str %s, ptr %buf) alwaysinline {
entry:
  %a = extractvalue %nyx.str %s, 0
  %b = extractvalue %nyx.str %s, 1
  store ptr %a, ptr %buf
  %curto = icmp slt i64 %b, 0
  %p = select i1 %curto, ptr %buf, ptr %a
  ret ptr %p
}

define internal i64 @nyx_texto_tam(%nyx.str %s) alwaysinline {
entry:
  %b = extractvalue %nyx.str %s, 1
  %n = and i64 %b, 9223372036854775807
  ret i64 %n
}

; Os n bytes (de 1 a 8) a partir de q, como o primeiro campo da forma curta.
; Lê só bytes que existem: de 4 a 8, os 4 primeiros e os 4 últimos (que se
; sobrepõem, com os mesmos bytes nas mesmas posições); de 1 a 3, o primeiro,
; o do meio e o último. Igual a prefixo() no runtime.
define internal ptr @nyx_texto_curto(ptr %q, i64 %n) {
entry:
  %n4 = icmp uge i64 %n, 4
  br i1 %n4, label %quatro, label %poucos
quatro:
  %a = load i32, ptr %q, align 1
  %qf = getelementptr i8, ptr %q, i64 %n
  %qb = getelementptr i8, ptr %qf, i64 -4
  %b = load i32, ptr %qb, align 1
  %a64 = zext i32 %a to i64
  %b64 = zext i32 %b to i64
  %sh = shl i64 %n, 3
  %sh2 = sub i64 %sh, 32
  %bs = shl i64 %b64, %sh2
  %x4 = or i64 %a64, %bs
  br label %fim
poucos:
  %c0 = load i8, ptr %q, align 1
  %im = lshr i64 %n, 1
  %qm = getelementptr i8, ptr %q, i64 %im
  %cm = load i8, ptr %qm, align 1
  %il = sub i64 %n, 1
  %ql = getelementptr i8, ptr %q, i64 %il
  %cl = load i8, ptr %ql, align 1
  %z0 = zext i8 %c0 to i64
  %zm = zext i8 %cm to i64
  %zl = zext i8 %cl to i64
  %shm = shl i64 %im, 3
  %shl = shl i64 %il, 3
  %ym = shl i64 %zm, %shm
  %yl = shl i64 %zl, %shl
  %x0 = or i64 %z0, %ym
  %x1 = or i64 %x0, %yl
  br label %fim
fim:
  %x = phi i64 [ %x4, %quatro ], [ %x1, %poucos ]
  %p = inttoptr i64 %x to ptr
  ret ptr %p
}

; O texto com os bytes q[0..n), na forma certa: o vazio, a forma curta (com
; os bytes copiados) ou { q, n } (que continua apontando para q).
define internal %nyx.str @nyx_texto_de(ptr %q, i64 %n) {
entry:
  %vazio = icmp eq i64 %n, 0
  br i1 %vazio, label %e_vazio, label %ve
e_vazio:
  ret %nyx.str zeroinitializer
ve:
  %curto = icmp ule i64 %n, 8
  br i1 %curto, label %e_curto, label %e_longo
e_curto:
  %x = call ptr @nyx_texto_curto(ptr %q, i64 %n)
  %nf = or i64 %n, -9223372036854775808
  %c0 = insertvalue %nyx.str undef, ptr %x, 0
  %c1 = insertvalue %nyx.str %c0, i64 %nf, 1
  ret %nyx.str %c1
e_longo:
  %l0 = insertvalue %nyx.str undef, ptr %q, 0
  %l1 = insertvalue %nyx.str %l0, i64 %n, 1
  ret %nyx.str %l1
}

; O byte i de s (0 <= i < tamanho, conferido por quem chama), como número.
define internal i64 @nyx_texto_byte(%nyx.str %s, i64 %i) {
entry:
  %a = extractvalue %nyx.str %s, 0
  %b = extractvalue %nyx.str %s, 1
  %curto = icmp slt i64 %b, 0
  br i1 %curto, label %e_curto, label %e_longo
e_curto:
  %x = ptrtoint ptr %a to i64
  %sh = shl i64 %i, 3
  %y = lshr i64 %x, %sh
  %yc = and i64 %y, 255
  br label %fim
e_longo:
  %q = getelementptr i8, ptr %a, i64 %i
  %c = load i8, ptr %q, align 1
  %zc = zext i8 %c to i64
  br label %fim
fim:
  %r = phi i64 [ %yc, %e_curto ], [ %zc, %e_longo ]
  ret i64 %r
}

; O byte c (0 a 255) como texto de tamanho 1 (forma curta).
define internal %nyx.str @nyx_texto_um(i64 %c) alwaysinline {
entry:
  %p = inttoptr i64 %c to ptr
  %r0 = insertvalue %nyx.str undef, ptr %p, 0
  %r = insertvalue %nyx.str %r0, i64 -9223372036854775807, 1
  ret %nyx.str %r
}

; a + b com textos. Se o resultado cabe na forma curta, os bytes são juntados
; ali mesmo, sem memória; senão, os bytes de a seguidos dos de b (veja
; nyx_str_junta no runtime, que aproveita o espaço de a quando dá).
define internal %nyx.str @nyx_str_concat(%nyx.str %a, %nyx.str %b) {
entry:
  %ba = alloca i64
  %bb = alloca i64
  %na = call i64 @nyx_texto_tam(%nyx.str %a)
  %nb = call i64 @nyx_texto_tam(%nyx.str %b)
  %a_vazio = icmp eq i64 %na, 0
  br i1 %a_vazio, label %so_b, label %ve_b
so_b:
  ret %nyx.str %b
ve_b:
  %b_vazio = icmp eq i64 %nb, 0
  br i1 %b_vazio, label %so_a, label %junta
so_a:
  ret %nyx.str %a
junta:
  %n = add i64 %na, %nb
  %curto = icmp ule i64 %n, 8
  br i1 %curto, label %cola, label %longo
cola:
  ; os dois têm de 1 a 7 bytes, então estão na forma curta
  %a0 = extractvalue %nyx.str %a, 0
  %b0 = extractvalue %nyx.str %b, 0
  %xa = ptrtoint ptr %a0 to i64
  %xb = ptrtoint ptr %b0 to i64
  %sh = shl i64 %na, 3
  %xb2 = shl i64 %xb, %sh
  %x = or i64 %xa, %xb2
  %px = inttoptr i64 %x to ptr
  %nf = or i64 %n, -9223372036854775808
  %c0 = insertvalue %nyx.str undef, ptr %px, 0
  %c1 = insertvalue %nyx.str %c0, i64 %nf, 1
  ret %nyx.str %c1
longo:
  %pa = call ptr @nyx_texto_abre(%nyx.str %a, ptr %ba)
  %pb = call ptr @nyx_texto_abre(%nyx.str %b, ptr %bb)
  %p = call ptr @nyx_str_junta(ptr %pa, i64 %na, ptr %pb, i64 %nb)
  %r0 = insertvalue %nyx.str undef, ptr %p, 0
  %r = insertvalue %nyx.str %r0, i64 %n, 1
  ret %nyx.str %r
}

; a == b com textos: o segundo campo (tamanho e forma) igual e, na forma
; curta, o primeiro igual; na longa, os mesmos bytes.
define internal i1 @nyx_str_eq(%nyx.str %a, %nyx.str %b) {
entry:
  %na = extractvalue %nyx.str %a, 1
  %nb = extractvalue %nyx.str %b, 1
  %mesmo_tamanho = icmp eq i64 %na, %nb
  br i1 %mesmo_tamanho, label %compara, label %fim
compara:
  %pa = extractvalue %nyx.str %a, 0
  %pb = extractvalue %nyx.str %b, 0
  %curto = icmp slt i64 %na, 0
  br i1 %curto, label %e_curto, label %e_longo
e_curto:
  %iguais_c = icmp eq ptr %pa, %pb
  br label %fim
e_longo:
  %c = call i32 @memcmp(ptr %pa, ptr %pb, i64 %na)
  %iguais = icmp eq i32 %c, 0
  br label %fim
fim:
  %r = phi i1 [ false, %entry ], [ %iguais_c, %e_curto ], [ %iguais, %e_longo ]
  ret i1 %r
}

; Ordem alfabética por bytes: negativo se a < b, 0 se iguais, positivo se a > b.
define internal i32 @nyx_str_cmp(%nyx.str %a, %nyx.str %b) {
entry:
  %ba = alloca i64
  %bb = alloca i64
  %pa = call ptr @nyx_texto_abre(%nyx.str %a, ptr %ba)
  %na = call i64 @nyx_texto_tam(%nyx.str %a)
  %pb = call ptr @nyx_texto_abre(%nyx.str %b, ptr %bb)
  %nb = call i64 @nyx_texto_tam(%nyx.str %b)
  %a_menor = icmp ult i64 %na, %nb
  %m = select i1 %a_menor, i64 %na, i64 %nb
  %c = call i32 @memcmp(ptr %pa, ptr %pb, i64 %m)
  %difere = icmp ne i32 %c, 0
  br i1 %difere, label %pronto, label %pelo_tamanho
pronto:
  ret i32 %c
pelo_tamanho:
  ; começo igual: o mais curto vem antes ("ab" < "abc")
  %a_maior = icmp ugt i64 %na, %nb
  %x = zext i1 %a_maior to i32
  %y = zext i1 %a_menor to i32
  %r = sub i32 %x, %y
  ret i32 %r
}

; s[i]: o byte i como texto de tamanho 1. Vale de 0 a n-1 (s[-k] com k fixo
; no código usa nyx_str_index_fim). Fora do texto, para o programa com a
; linha do erro.
define internal %nyx.str @nyx_str_index(%nyx.str %s, i64 %i, i64 %linha) {
entry:
  %n = call i64 @nyx_texto_tam(%nyx.str %s)
  ; comparação sem sinal: um teste só cobre i < 0 e i >= n
  %dentro = icmp ult i64 %i, %n
  br i1 %dentro, label %ok, label %erro
erro:
  call void @nyx_erro_indice(i64 %i, i64 %n, i64 %linha)
  unreachable
ok:
  %c = call i64 @nyx_texto_byte(%nyx.str %s, i64 %i)
  %r = call %nyx.str @nyx_texto_um(i64 %c)
  ret %nyx.str %r
}

; s[-k] com k fixo no código (como s[-1]): conta do fim.
define internal %nyx.str @nyx_str_index_fim(%nyx.str %s, i64 %k, i64 %linha) {
entry:
  %n = call i64 @nyx_texto_tam(%nyx.str %s)
  %j = add i64 %n, %k
  %dentro = icmp ult i64 %j, %n
  br i1 %dentro, label %ok, label %erro_fim
erro_fim:
  call void @nyx_erro_indice(i64 %k, i64 %n, i64 %linha)
  unreachable
ok:
  %c = call i64 @nyx_texto_byte(%nyx.str %s, i64 %j)
  %r = call %nyx.str @nyx_texto_um(i64 %c)
  ret %nyx.str %r
}

; s[a:b] como no Python: lado que falta vira o começo ou o fim, negativo conta
; do fim, e tudo é limitado ao texto. Pedaço de mais de 8 bytes não copia:
; aponta para dentro de s (que então está na forma longa).
define internal %nyx.str @nyx_str_slice(%nyx.str %s, i64 %a, i1 %tem_a, i64 %b, i1 %tem_b) {
entry:
  %buf = alloca i64
  %p = call ptr @nyx_texto_abre(%nyx.str %s, ptr %buf)
  %n = call i64 @nyx_texto_tam(%nyx.str %s)
  %a0 = select i1 %tem_a, i64 %a, i64 0
  %b0 = select i1 %tem_b, i64 %b, i64 %n
  %a_neg = icmp slt i64 %a0, 0
  %a_fim = add i64 %a0, %n
  %a1 = select i1 %a_neg, i64 %a_fim, i64 %a0
  %b_neg = icmp slt i64 %b0, 0
  %b_fim = add i64 %b0, %n
  %b1 = select i1 %b_neg, i64 %b_fim, i64 %b0
  %a2 = call i64 @llvm.smax.i64(i64 %a1, i64 0)
  %a3 = call i64 @llvm.smin.i64(i64 %a2, i64 %n)
  %b2 = call i64 @llvm.smax.i64(i64 %b1, i64 0)
  %b3 = call i64 @llvm.smin.i64(i64 %b2, i64 %n)
  ; fim antes do começo: pedaço vazio
  %b4 = call i64 @llvm.smax.i64(i64 %b3, i64 %a3)
  %q = getelementptr i8, ptr %p, i64 %a3
  %tam = sub i64 %b4, %a3
  %r = call %nyx.str @nyx_texto_de(ptr %q, i64 %tam)
  ret %nyx.str %r
}

; Funções do runtime que recebem os bytes de um texto (endereço e tamanho),
; chamadas com o texto inteiro: o texto é aberto aqui (veja nyx_texto_abre).
define internal void @nyx_print_texto(%nyx.str %s) {
entry:
  %buf = alloca i64
  %p = call ptr @nyx_texto_abre(%nyx.str %s, ptr %buf)
  %n = call i64 @nyx_texto_tam(%nyx.str %s)
  call void @nyx_print_str(ptr %p, i64 %n)
  ret void
}

define internal void @nyx_print_repr_texto(%nyx.str %s) {
entry:
  %buf = alloca i64
  %p = call ptr @nyx_texto_abre(%nyx.str %s, ptr %buf)
  %n = call i64 @nyx_texto_tam(%nyx.str %s)
  call void @nyx_print_repr_str(ptr %p, i64 %n)
  ret void
}

; x in c, com textos
define internal i1 @nyx_texto_contem(%nyx.str %c, %nyx.str %x) {
entry:
  %bc = alloca i64
  %bx = alloca i64
  %pc = call ptr @nyx_texto_abre(%nyx.str %c, ptr %bc)
  %nc = call i64 @nyx_texto_tam(%nyx.str %c)
  %px = call ptr @nyx_texto_abre(%nyx.str %x, ptr %bx)
  %nx = call i64 @nyx_texto_tam(%nyx.str %x)
  %r = call i1 @nyx_str_contains(ptr %pc, i64 %nc, ptr %px, i64 %nx)
  ret i1 %r
}

define internal i64 @nyx_texto_int(%nyx.str %s, i64 %linha) {
entry:
  %buf = alloca i64
  %p = call ptr @nyx_texto_abre(%nyx.str %s, ptr %buf)
  %n = call i64 @nyx_texto_tam(%nyx.str %s)
  %r = call i64 @nyx_str_to_i64(ptr %p, i64 %n, i64 %linha)
  ret i64 %r
}

define internal double @nyx_texto_float(%nyx.str %s, i64 %linha) {
entry:
  %buf = alloca i64
  %p = call ptr @nyx_texto_abre(%nyx.str %s, ptr %buf)
  %n = call i64 @nyx_texto_tam(%nyx.str %s)
  %r = call double @nyx_str_to_f64(ptr %p, i64 %n, i64 %linha)
  ret double %r
}

define internal i64 @nyx_texto_ord(%nyx.str %s, i64 %linha) {
entry:
  %buf = alloca i64
  %p = call ptr @nyx_texto_abre(%nyx.str %s, ptr %buf)
  %n = call i64 @nyx_texto_tam(%nyx.str %s)
  %r = call i64 @nyx_ord(ptr %p, i64 %n, i64 %linha)
  ret i64 %r
}

define internal void @nyx_texto_read_file(%nyx.str %s, i64 %linha, ptr %out) {
entry:
  %buf = alloca i64
  %p = call ptr @nyx_texto_abre(%nyx.str %s, ptr %buf)
  %n = call i64 @nyx_texto_tam(%nyx.str %s)
  call void @nyx_read_file(ptr %p, i64 %n, i64 %linha, ptr %out)
  ret void
}

define internal void @nyx_texto_write_file(%nyx.str %s, %nyx.str %t, i64 %linha) {
entry:
  %bs = alloca i64
  %bt = alloca i64
  %ps = call ptr @nyx_texto_abre(%nyx.str %s, ptr %bs)
  %ns = call i64 @nyx_texto_tam(%nyx.str %s)
  %pt = call ptr @nyx_texto_abre(%nyx.str %t, ptr %bt)
  %nt = call i64 @nyx_texto_tam(%nyx.str %t)
  call void @nyx_write_file(ptr %ps, i64 %ns, ptr %pt, i64 %nt, i64 %linha)
  ret void
}

define internal i64 @nyx_texto_run(%nyx.str %s, i64 %linha) {
entry:
  %buf = alloca i64
  %p = call ptr @nyx_texto_abre(%nyx.str %s, ptr %buf)
  %n = call i64 @nyx_texto_tam(%nyx.str %s)
  %r = call i64 @nyx_run(ptr %p, i64 %n, i64 %linha)
  ret i64 %r
}

; Endereço do item i da lista (cada item com `tam` bytes). Vale de 0 a n-1;
; fora disso (negativo também), para o programa com a linha do erro. Uma
; comparação sem sinal cobre os dois lados: um i negativo vira um número
; enorme. Depois dela, o LLVM sabe que 0 <= i < n <= 2^56, e que i + 1 e
; i - 1 não estouram.
define internal ptr @nyx_list_slot(ptr %l, i64 %i, i64 %tam, i64 %linha) {
entry:
  %pn = getelementptr %nyx.list, ptr %l, i32 0, i32 1
  %n = load i64, ptr %pn, !tbaa !9002, !range !9102
  %dentro = icmp ult i64 %i, %n
  br i1 %dentro, label %ok, label %erro
erro:
  call void @nyx_erro_indice_lista(i64 %i, i64 %n, i64 %linha)
  unreachable
ok:
  %dados = load ptr, ptr %l, !tbaa !9001
  %bytes = mul i64 %i, %tam
  %q = getelementptr i8, ptr %dados, i64 %bytes
  ret ptr %q
}

; lista[-k] com k fixo no código (como l[-1]): conta do fim.
define internal ptr @nyx_list_slot_fim(ptr %l, i64 %k, i64 %tam, i64 %linha) {
entry:
  %pn = getelementptr %nyx.list, ptr %l, i32 0, i32 1
  %n = load i64, ptr %pn, !tbaa !9002, !range !9102
  %j = add i64 %n, %k
  %dentro = icmp ult i64 %j, %n
  br i1 %dentro, label %ok, label %erro
erro:
  call void @nyx_erro_indice_lista(i64 %k, i64 %n, i64 %linha)
  unreachable
ok:
  %dados = load ptr, ptr %l, !tbaa !9001
  %bytes = mul i64 %j, %tam
  %q = getelementptr i8, ptr %dados, i64 %bytes
  ret ptr %q
}

; l.append(x), parte 1: abre espaço no fim (crescendo se encheu) e devolve o
; endereço do item novo. Quem chama guarda o valor lá.
define internal ptr @nyx_list_push(ptr %l, i64 %tam) {
entry:
  %pn = getelementptr %nyx.list, ptr %l, i32 0, i32 1
  %pcap = getelementptr %nyx.list, ptr %l, i32 0, i32 2
  %n = load i64, ptr %pn, !tbaa !9002, !range !9102
  %cap = load i64, ptr %pcap, !tbaa !9003
  %cheia = icmp eq i64 %n, %cap
  br i1 %cheia, label %cresce, label %guarda
cresce:
  call void @nyx_list_grow(ptr %l, i64 %tam)
  br label %guarda
guarda:
  %n1 = add i64 %n, 1
  store i64 %n1, ptr %pn, !tbaa !9002
  %dados = load ptr, ptr %l, !tbaa !9001
  %bytes = mul i64 %n, %tam
  %q = getelementptr i8, ptr %dados, i64 %bytes
  ret ptr %q
}

; l.pop(): tira o último item e devolve o endereço dele (quem chama lê o valor
; logo em seguida, antes de qualquer append escrever por cima).
define internal ptr @nyx_list_pop(ptr %l, i64 %tam, i64 %linha) {
entry:
  %pn = getelementptr %nyx.list, ptr %l, i32 0, i32 1
  %n = load i64, ptr %pn, !tbaa !9002, !range !9102
  %vazia = icmp eq i64 %n, 0
  br i1 %vazia, label %erro, label %ok
erro:
  call void @nyx_erro_pop_vazia(i64 %linha)
  unreachable
ok:
  %n1 = sub i64 %n, 1
  store i64 %n1, ptr %pn, !tbaa !9002
  %dados = load ptr, ptr %l, !tbaa !9001
  %bytes = mul i64 %n1, %tam
  %q = getelementptr i8, ptr %dados, i64 %bytes
  ret ptr %q
}

; Contas com int que conferem o resultado. Um int tem 64 bits: quando a conta
; não cabe neles, o programa para com a linha do erro, em vez de dar um número
; errado em silêncio (como fazem o C e o Rust compilado em modo release).
; O LLVM tira a conferência quando prova que a conta cabe (i + 1 com i < n).
; Duas formas de cada conta:
; - @nyx_add_i64: entre duas variáveis. O resultado sai do próprio intrínseco
;   (uma conta só na máquina: add e jo).
; - @nyx_addk_i64: com um número fixo (n - 1, i * 7). O intrínseco só dá o
;   aviso de estouro e o resultado é um add nsw ("sem estouro com sinal"),
;   verdade porque o estouro já foi descartado. Com o nsw, o LLVM simplifica
;   cedo: (n - 1) - 2 vira n - 3, e chamadas iguais a funções puras são
;   juntadas. Com um número fixo, o LLVM junta a conferência e a conta.
define internal i64 @nyx_add_i64(i64 %a, i64 %b, i64 %linha) {
entry:
  %r = call { i64, i1 } @llvm.sadd.with.overflow.i64(i64 %a, i64 %b)
  %v = extractvalue { i64, i1 } %r, 0
  %estourou = extractvalue { i64, i1 } %r, 1
  br i1 %estourou, label %erro, label %ok
erro:
  call void @nyx_erro_estouro(i64 %linha)
  unreachable
ok:
  ret i64 %v
}

define internal i64 @nyx_addk_i64(i64 %a, i64 %b, i64 %linha) {
entry:
  %r = call { i64, i1 } @llvm.sadd.with.overflow.i64(i64 %a, i64 %b)
  %estourou = extractvalue { i64, i1 } %r, 1
  br i1 %estourou, label %erro, label %ok
erro:
  call void @nyx_erro_estouro(i64 %linha)
  unreachable
ok:
  %v = add nsw i64 %a, %b
  ret i64 %v
}

define internal i64 @nyx_sub_i64(i64 %a, i64 %b, i64 %linha) {
entry:
  %r = call { i64, i1 } @llvm.ssub.with.overflow.i64(i64 %a, i64 %b)
  %v = extractvalue { i64, i1 } %r, 0
  %estourou = extractvalue { i64, i1 } %r, 1
  br i1 %estourou, label %erro, label %ok
erro:
  call void @nyx_erro_estouro(i64 %linha)
  unreachable
ok:
  ret i64 %v
}

define internal i64 @nyx_subk_i64(i64 %a, i64 %b, i64 %linha) {
entry:
  %r = call { i64, i1 } @llvm.ssub.with.overflow.i64(i64 %a, i64 %b)
  %estourou = extractvalue { i64, i1 } %r, 1
  br i1 %estourou, label %erro, label %ok
erro:
  call void @nyx_erro_estouro(i64 %linha)
  unreachable
ok:
  %v = sub nsw i64 %a, %b
  ret i64 %v
}

define internal i64 @nyx_mul_i64(i64 %a, i64 %b, i64 %linha) {
entry:
  %r = call { i64, i1 } @llvm.smul.with.overflow.i64(i64 %a, i64 %b)
  %v = extractvalue { i64, i1 } %r, 0
  %estourou = extractvalue { i64, i1 } %r, 1
  br i1 %estourou, label %erro, label %ok
erro:
  call void @nyx_erro_estouro(i64 %linha)
  unreachable
ok:
  ret i64 %v
}

define internal i64 @nyx_mulk_i64(i64 %a, i64 %b, i64 %linha) {
entry:
  %r = call { i64, i1 } @llvm.smul.with.overflow.i64(i64 %a, i64 %b)
  %estourou = extractvalue { i64, i1 } %r, 1
  br i1 %estourou, label %erro, label %ok
erro:
  call void @nyx_erro_estouro(i64 %linha)
  unreachable
ok:
  %v = mul nsw i64 %a, %b
  ret i64 %v
}

; Confere o divisor antes de dividir. No LLVM, dividir por zero e dividir o
; menor int por -1 (o resultado não cabe) não têm resultado definido: o
; programa poderia fazer qualquer coisa.
define internal void @nyx_confere_divisao(i64 %a, i64 %b, i64 %linha) {
entry:
  %zero = icmp eq i64 %b, 0
  br i1 %zero, label %erro_zero, label %ve_estouro
erro_zero:
  call void @nyx_erro_divisao_zero(i64 %linha)
  unreachable
ve_estouro:
  %menor = icmp eq i64 %a, -9223372036854775808
  %menos_um = icmp eq i64 %b, -1
  %estourou = and i1 %menor, %menos_um
  br i1 %estourou, label %erro_estouro, label %ok
erro_estouro:
  call void @nyx_erro_estouro(i64 %linha)
  unreachable
ok:
  ret void
}

define internal i64 @nyx_div_i64(i64 %a, i64 %b, i64 %linha) {
entry:
  call void @nyx_confere_divisao(i64 %a, i64 %b, i64 %linha)
  %q = sdiv i64 %a, %b
  ret i64 %q
}

; O resto de qualquer número por -1 é 0. O srem do menor int por -1 não tem
; resultado definido no LLVM, então -1 é tratado antes.
define internal i64 @nyx_rem_i64(i64 %a, i64 %b, i64 %linha) {
entry:
  %zero = icmp eq i64 %b, 0
  br i1 %zero, label %erro, label %ve_menos_um
erro:
  call void @nyx_erro_divisao_zero(i64 %linha)
  unreachable
ve_menos_um:
  %menos_um = icmp eq i64 %b, -1
  br i1 %menos_um, label %fim, label %divide
divide:
  %r = srem i64 %a, %b
  br label %fim
fim:
  %res = phi i64 [ 0, %ve_menos_um ], [ %r, %divide ]
  ret i64 %res
}

; -x: o menor int não tem oposto que caiba em 64 bits.
define internal i64 @nyx_neg_i64(i64 %a, i64 %linha) {
entry:
  %r = call i64 @nyx_sub_i64(i64 0, i64 %a, i64 %linha)
  ret i64 %r
}

; a << n e a >> n: n tem que ir de 0 a 63 (o int tem 64 bits). No <<, os bits
; que saem pela esquerda têm que ser só cópias do sinal; senão o resultado
; não cabe e é estouro, como no a * 2 ** n.
define internal i64 @nyx_shl_i64(i64 %a, i64 %n, i64 %linha) {
entry:
  %dentro = icmp ult i64 %n, 64
  br i1 %dentro, label %desloca, label %erro_n
erro_n:
  call void @nyx_erro_deslocamento(i64 %n, i64 %linha)
  unreachable
desloca:
  %r = shl i64 %a, %n
  %volta = ashr i64 %r, %n
  %cabe = icmp eq i64 %volta, %a
  br i1 %cabe, label %ok, label %erro_estouro
erro_estouro:
  call void @nyx_erro_estouro(i64 %linha)
  unreachable
ok:
  ret i64 %r
}

define internal i64 @nyx_shr_i64(i64 %a, i64 %n, i64 %linha) {
entry:
  %dentro = icmp ult i64 %n, 64
  br i1 %dentro, label %ok, label %erro
erro:
  call void @nyx_erro_deslocamento(i64 %n, i64 %linha)
  unreachable
ok:
  %r = ashr i64 %a, %n
  ret i64 %r
}

; int(x) com float: corta as casas. NaN, infinito e números fora do int
; param o programa (no LLVM, converter esses valores não tem resultado definido).
define internal i64 @nyx_f64_to_i64(double %v, i64 %linha) {
entry:
  ; comparações "ordenadas" (oge, olt) dão false com NaN
  %acima = fcmp oge double %v, -9.223372036854775808e18
  %abaixo = fcmp olt double %v, 9.223372036854775808e18
  %cabe = and i1 %acima, %abaixo
  br i1 %cabe, label %ok, label %erro
erro:
  call void @nyx_erro_float_int(double %v, i64 %linha)
  unreachable
ok:
  %r = fptosi double %v to i64
  ret i64 %r
}

; b ** e com inteiros: potência por quadrados (13 = 1101 em binário,
; então 3 ** 13 = 3^1 * 3^4 * 3^8). Expoente negativo: 1 e -1 dão 1 ou -1,
; o resto dá 0 (o valor de verdade fica entre 0 e 1). As multiplicações
; conferem estouro; a base só é elevada ao quadrado se ainda faltar expoente,
; para não acusar estouro numa conta que não seria usada.
define internal i64 @nyx_pow_i64(i64 %b, i64 %e, i64 %linha) {
entry:
  %negativo = icmp slt i64 %e, 0
  br i1 %negativo, label %exp_negativo, label %laco
exp_negativo:
  %eh_um = icmp eq i64 %b, 1
  %eh_menos_um = icmp eq i64 %b, -1
  %impar = trunc i64 %e to i1
  %menos_um_resultado = select i1 %impar, i64 -1, i64 1
  %r1 = select i1 %eh_menos_um, i64 %menos_um_resultado, i64 0
  %r2 = select i1 %eh_um, i64 1, i64 %r1
  ret i64 %r2
laco:
  %res = phi i64 [ 1, %entry ], [ %res2, %quadrado ]
  %base = phi i64 [ %b, %entry ], [ %base2, %quadrado ]
  %exp = phi i64 [ %e, %entry ], [ %exp2, %quadrado ]
  %acabou = icmp eq i64 %exp, 0
  br i1 %acabou, label %fim, label %passo
passo:
  %bit = trunc i64 %exp to i1
  br i1 %bit, label %multiplica, label %depois
multiplica:
  %vezes = call i64 @nyx_mul_i64(i64 %res, i64 %base, i64 %linha)
  br label %depois
depois:
  %res2 = phi i64 [ %res, %passo ], [ %vezes, %multiplica ]
  %exp2 = lshr i64 %exp, 1
  %falta = icmp ne i64 %exp2, 0
  br i1 %falta, label %quadrado, label %fim2
quadrado:
  %base2 = call i64 @nyx_mul_i64(i64 %base, i64 %base, i64 %linha)
  br label %laco
fim2:
  ret i64 %res2
fim:
  ret i64 %res
}

; a // b com inteiros: divide arredondando para baixo. O sdiv corta as casas
; (-7 / 2 = -3); se sobrou resto e os sinais são diferentes, tira 1 (-4).
define internal i64 @nyx_floordiv_i64(i64 %a, i64 %b, i64 %linha) {
entry:
  call void @nyx_confere_divisao(i64 %a, i64 %b, i64 %linha)
  %q = sdiv i64 %a, %b
  %r = srem i64 %a, %b
  %tem_resto = icmp ne i64 %r, 0
  %sinais = xor i64 %r, %b
  %sinais_diferentes = icmp slt i64 %sinais, 0
  %ajusta = and i1 %tem_resto, %sinais_diferentes
  %menos_um = sext i1 %ajusta to i64
  %res = add i64 %q, %menos_um
  ret i64 %res
}

; Prefetch das buscas futuras num dicionário de chave int (veja
; src/adianta.rs). @nyx_dict_grande: vale a pena? O runtime diz no campo 15
; do NyxDict (adianta): só num dicionário grande, com o hash rápido. Outros
; campos lidos: 4 tam_entrada, 6 entradas, 7 lugares, 8 bits.
define internal i1 @nyx_dict_grande(ptr %d) alwaysinline {
  %p = getelementptr i64, ptr %d, i64 15
  %a = load i64, ptr %p
  %vale = icmp ne i64 %a, 0
  ret i1 %vale
}

; Caminho curto de busca com chave de texto curto (1 a 8 bytes): o mesmo de
; lugar_texto no runtime, colado no programa para não pagar a chamada. Só
; com o hash rápido (campo 9, forte, zerado); hash rapido_curto:
; dobra(pre ^ chave1 ^ P2, chave0 ^ n * P0 ^ P3), com pre os 8 bytes do
; texto (o primeiro campo, na forma curta) e n o tamanho. Até 8 lugares;
; acha a chave pela marca (32 bits de cima do lugar e do hash) e por n e
; pre da ChaveTexto (24 bytes: texto, tamanho, pre; o valor vem depois).
; Devolve o endereço do valor, ou null: chave longa, hash forte, lugar
; vazio (chave nova) ou busca longa. Aí quem chamou pergunta ao runtime,
; que decide tudo de novo com as mesmas regras.
define internal ptr @nyx_dict_texto_acha(ptr %d, ptr %a, i64 %b) alwaysinline {
entry:
  %curto = icmp slt i64 %b, 0
  br i1 %curto, label %olha_forte, label %nao
olha_forte:
  %pforte = getelementptr i64, ptr %d, i64 9
  %forte = load i64, ptr %pforte
  %fraco = icmp eq i64 %forte, 0
  br i1 %fraco, label %hash, label %nao
hash:
  %pre = ptrtoint ptr %a to i64
  %n = and i64 %b, 9223372036854775807
  %k1 = load i64, ptr @nyx_chave1
  %k0 = load i64, ptr @nyx_chave0
  %x1 = xor i64 %pre, %k1
  %x = xor i64 %x1, -8161530843051276573
  %np = mul i64 %n, -6884282663029611473
  %y1 = xor i64 %k0, %np
  %y = xor i64 %y1, 6384245875588680899
  %xw = zext i64 %x to i128
  %yw = zext i64 %y to i128
  %m = mul i128 %xw, %yw
  %lo = trunc i128 %m to i64
  %m_hi = lshr i128 %m, 64
  %hi = trunc i128 %m_hi to i64
  %h = xor i64 %lo, %hi
  %pbits = getelementptr i64, ptr %d, i64 8
  %bits = load i64, ptr %pbits
  %desloca = sub i64 64, %bits
  %j0 = lshr i64 %h, %desloca
  %marca = lshr i64 %h, 32
  %tam = shl i64 1, %bits
  %mascara = add i64 %tam, -1
  %plug = getelementptr i64, ptr %d, i64 7
  %lugares = load ptr, ptr %plug
  %pent = getelementptr i64, ptr %d, i64 6
  %entradas = load ptr, ptr %pent
  %pte = getelementptr i64, ptr %d, i64 4
  %te = load i64, ptr %pte
  br label %sonda
sonda:
  %j = phi i64 [ %j0, %hash ], [ %jn, %prox ]
  %s = phi i64 [ 0, %hash ], [ %sn, %prox ]
  %pl = getelementptr i64, ptr %lugares, i64 %j
  %l = load i64, ptr %pl
  %vazio = icmp eq i64 %l, 0
  br i1 %vazio, label %nao, label %olha_marca
olha_marca:
  %lm = lshr i64 %l, 32
  %mesma = icmp eq i64 %lm, %marca
  br i1 %mesma, label %confere, label %prox
confere:
  %i = and i64 %l, 4294967295
  %i0 = add i64 %i, -1
  %off = mul i64 %i0, %te
  %e = getelementptr i8, ptr %entradas, i64 %off
  %pen = getelementptr i8, ptr %e, i64 8
  %en = load i64, ptr %pen
  %pep = getelementptr i8, ptr %e, i64 16
  %ep = load i64, ptr %pep
  %ok1 = icmp eq i64 %en, %b
  %ok2 = icmp eq i64 %ep, %pre
  %ok = and i1 %ok1, %ok2
  br i1 %ok, label %achou, label %prox
achou:
  %v = getelementptr i8, ptr %e, i64 24
  ret ptr %v
prox:
  %jn1 = add i64 %j, 1
  %jn = and i64 %jn1, %mascara
  %sn = add i64 %s, 1
  %mais = icmp ult i64 %sn, 8
  br i1 %mais, label %sonda, label %nao
nao:
  ret ptr null
}

; @nyx_dict_adianta: pede o lugar da chave k2 na tabela e a entrada da
; chave k1 (cujo lugar foi pedido voltas antes), com o mesmo hash de
; lugar_int no runtime: k * (chave1 | 1) + chave0, bits de cima. O lugar
; lido está sempre dentro da tabela (o deslocamento deixa só `bits` bits); a
; entrada pode ser de mentira (lugar vazio), mas prefetch nunca falha.
define internal void @nyx_dict_adianta(ptr %d, i64 %k1, i64 %k2) alwaysinline {
  %pbits = getelementptr i64, ptr %d, i64 8
  %bits = load i64, ptr %pbits
  %c1 = load i64, ptr @nyx_chave1
  %a = or i64 %c1, 1
  %b = load i64, ptr @nyx_chave0
  %desloca = sub i64 64, %bits
  %plug = getelementptr i64, ptr %d, i64 7
  %lugares = load ptr, ptr %plug
  %m2 = mul i64 %k2, %a
  %h2 = add i64 %m2, %b
  %j2 = lshr i64 %h2, %desloca
  %p2 = getelementptr i64, ptr %lugares, i64 %j2
  call void @llvm.prefetch.p0(ptr %p2, i32 0, i32 3, i32 1)
  %m1 = mul i64 %k1, %a
  %h1 = add i64 %m1, %b
  %j1 = lshr i64 %h1, %desloca
  %p1 = getelementptr i64, ptr %lugares, i64 %j1
  %l1 = load i64, ptr %p1
  %i1 = and i64 %l1, 4294967295
  %i0 = add i64 %i1, -1
  %pte = getelementptr i64, ptr %d, i64 4
  %te = load i64, ptr %pte
  %pent = getelementptr i64, ptr %d, i64 6
  %entradas = load ptr, ptr %pent
  %off = mul i64 %i0, %te
  %e = getelementptr i8, ptr %entradas, i64 %off
  call void @llvm.prefetch.p0(ptr %e, i32 0, i32 3, i32 1)
  ret void
}
"#;

fn llty(t: &Type) -> &'static str {
    match t {
        Type::I64 => "i64",
        Type::F64 => "double",
        Type::Bool => "i1",
        Type::Str => "%nyx.str",
        Type::List(_) | Type::Named(_) | Type::Dict(..) => "ptr",
        Type::Unit => "void",
    }
}

fn zero(t: &Type) -> &'static str {
    match t {
        Type::I64 => "0",
        Type::F64 => "0.0",
        Type::Bool => "false",
        Type::Str => "zeroinitializer",
        Type::List(_) | Type::Named(_) | Type::Dict(..) => "null",
        Type::Unit => "",
    }
}

/// Quantos bytes um item deste tipo ocupa dentro de uma lista.
fn item_size(t: &Type) -> usize {
    match t {
        Type::Str => 16,
        Type::Bool => 1,
        _ => 8, // int, float, listas e structs (um endereço)
    }
}

/// Nome da função que imprime uma lista deste tipo: "nyx_print<list[int]>".
fn printer_symbol(t: &Type) -> String {
    format!("@\"nyx_print<{}>\"", t)
}

/// Tipo do LLVM de uma variante: %"enum.Token.Numero".
fn variant_ty(en: &str, v: &str) -> String {
    format!("%\"enum.{}.{}\"", en, v)
}

/// Constante de uma variante sem campos: @"enum.Token.Mais".
fn variant_const(en: &str, v: &str) -> String {
    format!("@\"enum.{}.{}\"", en, v)
}

/// Tipo do LLVM com os campos da struct: %"struct.Ponto".
fn struct_ty(name: &str) -> String {
    format!("%\"struct.{}\"", name)
}

fn fn_symbol(name: &str) -> String {
    format!("@\"nyx_fn_{}\"", name)
}

/// Nome da cópia usada no inlining recursivo (veja `Gen::function`).
fn copy_symbol(name: &str) -> String {
    format!("@\"nyx_fn_{}.copia\"", name)
}

/// A função concreta `name` chama a si mesma em algum lugar destes comandos?
/// `targets` é a tabela do verificador: chamada (id) -> função concreta chamada.
type Targets = HashMap<usize, String>;

fn calls_itself(stmts: &[Stmt], name: &str, targets: &Targets) -> bool {
    stmts.iter().any(|s| stmt_calls(s, name, targets))
}

fn stmt_calls(s: &Stmt, name: &str, targets: &Targets) -> bool {
    match &s.kind {
        StmtKind::Assign { value, .. } => expr_calls(value, name, targets),
        StmtKind::Expr(e) => expr_calls(e, name, targets),
        StmtKind::IndexAssign {
            target,
            index,
            value,
            ..
        } => [target, index, value]
            .iter()
            .any(|x| expr_calls(x, name, targets)),
        StmtKind::FieldAssign { target, value, .. } => {
            expr_calls(target, name, targets) || expr_calls(value, name, targets)
        }
        StmtKind::Match { value, cases } => {
            expr_calls(value, name, targets)
                || cases.iter().any(|c| calls_itself(&c.body, name, targets))
        }
        StmtKind::If {
            branches,
            else_body,
        } => {
            branches
                .iter()
                .any(|(c, b)| expr_calls(c, name, targets) || calls_itself(b, name, targets))
                || else_body
                    .as_ref()
                    .is_some_and(|b| calls_itself(b, name, targets))
        }
        StmtKind::While { cond, body }
        | StmtKind::For {
            iter: cond, body, ..
        } => expr_calls(cond, name, targets) || calls_itself(body, name, targets),
        StmtKind::Return(Some(e)) => expr_calls(e, name, targets),
        StmtKind::Return(None) | StmtKind::Break | StmtKind::Continue | StmtKind::Pass => false,
    }
}

/// Para `s = s + a + b + ...` (ou `s += a + b + ...`, que o parser já
/// escreveu assim) com textos: as partes a, b, ... em ordem, se forem pelo
/// menos duas e nenhuma ler s. Juntar uma de cada vez dá o mesmo texto
/// (juntar é associativo) e as partes são calculadas na mesma ordem.
fn partes_do_fim<'a>(name: &str, value: &'a Expr) -> Option<Vec<&'a Expr>> {
    fn folhas<'a>(e: &'a Expr, v: &mut Vec<&'a Expr>) {
        match &e.kind {
            ExprKind::Binary(BinOp::Add, l, r) => {
                folhas(l, v);
                folhas(r, v);
            }
            _ => v.push(e),
        }
    }
    let mut v = Vec::new();
    folhas(value, &mut v);
    if v.len() < 3 || !matches!(&v[0].kind, ExprKind::Var(n) if n == name) {
        return None;
    }
    let mut le = false;
    for p in &v[1..] {
        crate::intercala::lidas(p, &mut |n| le |= n == name);
    }
    if le {
        return None;
    }
    Some(v.split_off(1))
}

fn expr_calls(e: &Expr, name: &str, targets: &Targets) -> bool {
    match &e.kind {
        ExprKind::Call(_, args) => {
            targets.get(&e.id).is_some_and(|t| t == name)
                || args.iter().any(|a| expr_calls(a, name, targets))
        }
        ExprKind::List(items) => items.iter().any(|a| expr_calls(a, name, targets)),
        ExprKind::Dict(pairs) => pairs
            .iter()
            .any(|(k, v)| expr_calls(k, name, targets) || expr_calls(v, name, targets)),
        ExprKind::Method(obj, _, args) => {
            expr_calls(obj, name, targets) || args.iter().any(|a| expr_calls(a, name, targets))
        }
        ExprKind::Unary(_, x) | ExprKind::Field(x, _) => expr_calls(x, name, targets),
        ExprKind::Binary(_, l, r) => expr_calls(l, name, targets) || expr_calls(r, name, targets),
        ExprKind::Index(v, i) => expr_calls(v, name, targets) || expr_calls(i, name, targets),
        ExprKind::Slice(v, a, b) => {
            expr_calls(v, name, targets)
                || [a, b]
                    .into_iter()
                    .flatten()
                    .any(|x| expr_calls(x, name, targets))
        }
        ExprKind::Int(_)
        | ExprKind::Float(_)
        | ExprKind::Bool(_)
        | ExprKind::Str(_)
        | ExprKind::Var(_) => false,
    }
}

/// Esta conta com int pode ser calculada mesmo sem ter sido pedida (o outro
/// lado de um if), sem nunca parar o programa a não ser por estouro? Números,
/// variáveis int, + - * e / % por um número fixo que não é 0 nem -1. Todas as
/// contas na mesma linha (`linha`), para o erro de estouro mostrar a linha
/// certa. `nos` conta as contas, para não calcular demais à toa.
/// Valor que não custa nada e não pode dar erro: número, texto, bool ou
/// variável (que não seja o dicionário `dn`).
fn valor_simples(e: &Expr, dn: &str) -> bool {
    match &e.kind {
        ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_) | ExprKind::Str(_) => true,
        ExprKind::Var(n) => n != dn,
        _ => false,
    }
}

fn conta_sem_parar(
    e: &Expr,
    linha: usize,
    vars: &HashMap<String, (String, Type)>,
    nos: &mut usize,
) -> bool {
    match &e.kind {
        ExprKind::Int(_) => true,
        ExprKind::Var(n) => vars.get(n).is_some_and(|v| v.1 == Type::I64),
        ExprKind::Unary(UnOp::Neg, x) => {
            *nos += 1;
            e.line == linha && conta_sem_parar(x, linha, vars, nos)
        }
        ExprKind::Binary(BinOp::Add | BinOp::Sub | BinOp::Mul, l, r) => {
            *nos += 1;
            e.line == linha
                && conta_sem_parar(l, linha, vars, nos)
                && conta_sem_parar(r, linha, vars, nos)
        }
        ExprKind::Binary(BinOp::Div | BinOp::Rem, l, r) => {
            *nos += 1;
            matches!(r.kind, ExprKind::Int(k) if k != 0 && k != -1)
                && e.line == linha
                && conta_sem_parar(l, linha, vars, nos)
        }
        _ => false,
    }
}

/// Uma conta com no máximo uma variável int e números fixos, escrita como
/// a * var + b, e a faixa [lo, hi] de valores da variável em que nenhum
/// pedaço da conta estoura.
struct Afim {
    var: Option<String>,
    a: i128,
    b: i128,
    lo: i128,
    hi: i128,
}

fn afim(e: &Expr) -> Option<Afim> {
    let (min, max) = (i64::MIN as i128, i64::MAX as i128);
    // floor(p / q) e ceil(p / q), para q != 0
    let piso = |p: i128, q: i128| {
        if q > 0 {
            p.div_euclid(q)
        } else {
            (-p).div_euclid(-q)
        }
    };
    let teto = |p: i128, q: i128| -piso(-p, q);
    // o resultado a * x + b tem que caber nos 64 bits: aperta a faixa de x
    let cabe = |f: Afim| -> Option<Afim> {
        if f.a.abs() > (1 << 64) || f.b.abs() > (1 << 100) {
            return None;
        }
        let (lo, hi) = match f.a {
            0 => {
                return (min..=max).contains(&f.b).then_some(f);
            }
            a if a > 0 => (teto(min - f.b, a), piso(max - f.b, a)),
            a => (teto(max - f.b, a), piso(min - f.b, a)),
        };
        Some(Afim {
            lo: f.lo.max(lo),
            hi: f.hi.min(hi),
            ..f
        })
    };
    let junta = |x: Option<String>, y: Option<String>| match (x, y) {
        (Some(p), Some(q)) if p != q => Err(()),
        (p, q) => Ok(p.or(q)),
    };
    match &e.kind {
        ExprKind::Int(k) => Some(Afim {
            var: None,
            a: 0,
            b: *k as i128,
            lo: min,
            hi: max,
        }),
        ExprKind::Var(n) => Some(Afim {
            var: Some(n.clone()),
            a: 1,
            b: 0,
            lo: min,
            hi: max,
        }),
        ExprKind::Unary(UnOp::Neg, x) => {
            let f = afim(x)?;
            cabe(Afim {
                a: -f.a,
                b: -f.b,
                ..f
            })
        }
        ExprKind::Binary(op @ (BinOp::Add | BinOp::Sub | BinOp::Mul), l, r) => {
            let (f, g) = (afim(l)?, afim(r)?);
            let var = junta(f.var, g.var).ok()?;
            let (lo, hi) = (f.lo.max(g.lo), f.hi.min(g.hi));
            let (a, b) = match op {
                BinOp::Add => (f.a + g.a, f.b + g.b),
                BinOp::Sub => (f.a - g.a, f.b - g.b),
                // só número fixo vezes conta (x * x não é desta forma)
                _ if f.a == 0 => (g.a * f.b, g.b * f.b),
                _ if g.a == 0 => (f.a * g.b, f.b * g.b),
                _ => return None,
            };
            cabe(Afim { var, a, b, lo, hi })
        }
        _ => None,
    }
}

fn encode_string(s: &str) -> (String, usize) {
    let mut out = String::new();
    let bytes = s.as_bytes();
    for &b in bytes {
        if (0x20..0x7f).contains(&b) && b != b'"' && b != b'\\' {
            out.push(b as char);
        } else {
            let _ = write!(out, "\\{:02X}", b);
        }
    }
    out.push_str("\\00");
    (out, bytes.len() + 1)
}

/// Um valor já calculado: o texto do operando LLVM e seu tipo.
#[derive(Clone)]
struct Val {
    op: String,
    ty: Type,
}

struct Gen<'a> {
    /// Funções puras (só contas com int, float e bool): veja pure.rs.
    pure: HashSet<String>,
    checked: &'a Checked,
    out: String,
    strings: Vec<String>,
    tmp: usize,
    label: usize,
    cur_block: String,
    terminated: bool,
    vars: HashMap<String, (String, Type)>,
    loops: Vec<(String, String)>, // (rótulo do teste, rótulo de saída)
    ret_ty: Type,
    is_main: bool,
    /// Enquanto gera uma função recursiva: (nome dela, símbolo para onde vão
    /// as chamadas a ela mesma). Fora disso, None.
    self_call: Option<(String, String)>,
    /// Funções de impressão de listas já geradas (pelo tipo) e o código delas.
    printers: HashSet<Type>,
    printer_code: String,
    /// Enquanto gera a cópia rápida de um laço (veja rapido.rs): o que foi
    /// conferido antes dele. Fora disso, None.
    rapido: Option<Rapido>,
    /// Na cópia sem conferências de um laço de dois ponteiros (veja
    /// ponteiros.rs): as variáveis i e j, e as listas.
    ponteiros: Option<ponteiros::DoisPonteiros>,
    /// `v + 1` que não estoura (contadores de um laço intercalado, veja
    /// intercala.rs)
    contadores_seguros: Vec<String>,
    /// onde, em `out`, termina o bloco de entrada da função atual (para
    /// criar variáveis a mais lá, veja nova_local)
    entrada_pos: usize,
    n_extra: usize,
    /// Enquanto calcula o lado `sim` de um `if x % k == 0` que virou select:
    /// (x, k). Ali x / k é exata.
    divisao_exata: Option<(String, i64)>,
}

/// Um índice já calculado (veja Gen::indice): o valor e o sufixo da função
/// do runtime ("" para 0..n-1, "_fim" para um número fixo negativo).
struct Posicao {
    op: String,
    fim: &'static str,
}

/// `if k in d: d[k] op= soma else: d[k] = inicio` (veja Gen::contagem).
struct Contagem<'b> {
    dict: &'b Expr,
    chave: &'b Expr,
    op: BinOp,
    soma: &'b Expr,
    linha_soma: usize,
    inicio: &'b Expr,
}

/// O que vale dentro da cópia rápida de um laço.
struct Rapido {
    /// a variável do laço, que fica em [0, plano.contador_max]
    var: String,
    plano: Plano,
    /// por acesso (chave de rapido.rs): o endereço dos itens da lista e a
    /// base do índice, calculados antes do laço
    listas: HashMap<String, (String, Option<String>)>,
}

impl<'a> Gen<'a> {
    fn new_tmp(&mut self) -> String {
        self.tmp += 1;
        format!("%t{}", self.tmp)
    }

    /// Lê um item de lista. Um bool ocupa um byte (0 ou 1) e é lido como i8:
    /// assim o LLVM trata a lista como bytes comuns (memset, vetores).
    fn carrega_item(&mut self, dst: &str, lt: &str, p: &str) {
        if lt == "i1" {
            let b = self.new_tmp();
            self.emit(&format!(
                "{} = load i8, ptr {}{}, !range !9101",
                b, p, TB_ITEM
            ));
            self.emit(&format!("{} = trunc nuw i8 {} to i1", dst, b));
        } else {
            self.emit(&format!("{} = load {}, ptr {}{}", dst, lt, p, TB_ITEM));
        }
    }

    /// Grava um item de lista (bool como o byte 0 ou 1, veja carrega_item).
    fn guarda_item(&mut self, lt: &str, v: &str, p: &str) {
        if lt == "i1" {
            let b = self.new_tmp();
            self.emit(&format!("{} = zext i1 {} to i8", b, v));
            self.emit(&format!("store i8 {}, ptr {}{}", b, p, TB_ITEM));
        } else {
            self.emit(&format!("store {} {}, ptr {}{}", lt, v, p, TB_ITEM));
        }
    }

    fn new_label(&mut self, hint: &str) -> String {
        self.label += 1;
        format!("{}{}", hint, self.label)
    }

    /// Emite uma instrução. Se o bloco atual já terminou (depois de return,
    /// break...), abre um bloco novo inalcançável para manter o IR válido.
    fn emit(&mut self, line: &str) {
        if self.terminated {
            let l = self.new_label("dead");
            self.start_block(&l);
        }
        let _ = writeln!(self.out, "  {}", line);
    }

    fn terminate(&mut self, line: &str) {
        self.emit(line);
        self.terminated = true;
    }

    fn start_block(&mut self, label: &str) {
        let _ = writeln!(self.out, "{}:", label);
        self.cur_block = label.to_string();
        self.terminated = false;
    }

    fn branch_to(&mut self, label: &str) {
        if !self.terminated {
            self.terminate(&format!("br label %{}", label));
        }
    }

    fn setup_locals(&mut self, fn_name: &str, params: &[(String, Type)]) {
        self.vars.clear();
        self.tmp = 0;
        self.start_block("entry");
        // O runtime em C devolve textos escrevendo aqui. Fica no bloco de
        // entrada para não crescer a pilha a cada volta de um laço.
        self.emit("%nyx.tmp = alloca %nyx.str");
        let locals = self
            .checked
            .locals
            .get(fn_name)
            .cloned()
            .unwrap_or_default();
        for (i, (name, ty)) in locals.iter().enumerate() {
            if self.vars.contains_key(name) {
                continue;
            }
            let slot = format!("%v{}", i);
            self.emit(&format!("{} = alloca {}", slot, llty(ty)));
            self.emit(&format!("store {} {}, ptr {}", llty(ty), zero(ty), slot));
            self.vars.insert(name.clone(), (slot, ty.clone()));
        }
        for (i, (name, ty)) in params.iter().enumerate() {
            let slot = &self.vars[name].0;
            let line = format!("store {} %p{}, ptr {}", llty(ty), i, slot);
            self.emit(&line);
        }
        self.entrada_pos = self.out.len();
    }

    /// Uma variável a mais, criada no bloco de entrada da função (um alloca
    /// no meio de um laço cresceria a pilha a cada volta).
    fn nova_local(&mut self, ty: &Type) -> String {
        let slot = format!("%x{}", self.n_extra);
        self.n_extra += 1;
        let linha = format!("  {} = alloca {}\n", slot, llty(ty));
        self.out.insert_str(self.entrada_pos, &linha);
        self.entrada_pos += linha.len();
        slot
    }

    /// Inlining recursivo: o LLVM não cola uma função recursiva dentro dela
    /// mesma. Então, se `f` chama a si mesma, emitimos duas funções iguais que
    /// chamam uma à outra (f → f.copia → f). O LLVM cola a cópia dentro de `f`,
    /// e cada chamada de verdade passa a fazer o trabalho de duas. Se `f` não
    /// tem efeitos colaterais, o LLVM ainda junta as chamadas repetidas que
    /// aparecem: fib(n) = fib(n-2) + 2·fib(n-3) + fib(n-4).
    fn function(&mut self, f: &FnDef) {
        if calls_itself(&f.body, &f.name, &self.checked.call_targets) {
            let original = fn_symbol(&f.name);
            let copy = copy_symbol(&f.name);
            self.emit_function(f, &original, Some(copy.clone()));
            self.emit_function(f, &copy, Some(original));
        } else {
            self.emit_function(f, &fn_symbol(&f.name), None);
        }
        self.self_call = None;
    }

    fn emit_function(&mut self, f: &FnDef, symbol: &str, self_target: Option<String>) {
        let sig = &self.checked.sigs[&f.name];
        self.ret_ty = sig.ret.clone();
        self.is_main = false;
        self.self_call = self_target.map(|t| (f.name.clone(), t));
        let params: Vec<String> = sig
            .params
            .iter()
            .enumerate()
            .map(|(i, t)| format!("{} %p{}", llty(t), i))
            .collect();
        // internal: só o próprio programa chama esta função, o que libera o
        // otimizador para colar, mudar ou apagar a função.
        // nounwind: a Nyx não tem exceções; nada sai de uma função pulando.
        // memory(none): a função é pura (pure.rs).
        let attrs = if self.pure.contains(&f.name) {
            "nounwind memory(none)"
        } else {
            "nounwind"
        };
        let _ = writeln!(
            self.out,
            "define internal {} {}({}) {} {{",
            llty(&sig.ret),
            symbol,
            params.join(", "),
            attrs
        );
        let typed: Vec<(String, Type)> = f
            .params
            .iter()
            .zip(&sig.params)
            .map(|((n, _), t)| (n.clone(), t.clone()))
            .collect();
        self.setup_locals(&f.name, &typed);
        self.block(&f.body);
        // fim da função sem return explícito
        if !self.terminated {
            if sig.ret == Type::Unit {
                self.terminate("ret void");
            } else {
                let line = format!("ret {} {}", llty(&sig.ret), zero(&sig.ret));
                self.terminate(&line);
            }
        }
        self.out.push_str("}\n\n");
    }

    fn main_function(&mut self, stmts: &[Stmt]) {
        self.ret_ty = Type::Unit;
        self.is_main = true;
        self.out
            .push_str("define i32 @main(i32 %argc, ptr %argv) {\n");
        self.setup_locals(MAIN, &[]);
        self.emit("call void @nyx_init(i32 %argc, ptr %argv)");
        self.block(stmts);
        if !self.terminated {
            self.terminate("ret i32 0");
        }
        self.out.push_str("}\n");
    }

    fn block(&mut self, stmts: &[Stmt]) {
        for s in stmts {
            self.stmt(s);
        }
    }

    fn stmt(&mut self, s: &Stmt) {
        match &s.kind {
            StmtKind::Assign { name, value, .. }
                if self
                    .rapido
                    .as_ref()
                    .is_some_and(|r| r.plano.acumulador(name)) =>
            {
                // cópia rápida: x += conta, que já se sabe que não estoura
                let ExprKind::Binary(op, _, r) = &value.kind else {
                    unreachable!("rapido.rs só aceita x += e e x -= e")
                };
                let d = self.expr(r);
                let (slot, _) = self.vars[name].clone();
                let (x, t) = (self.new_tmp(), self.new_tmp());
                self.emit(&format!("{} = load i64, ptr {}", x, slot));
                let f = if *op == BinOp::Sub { "sub" } else { "add" };
                self.emit(&format!("{} = {} nsw i64 {}, {}", t, f, x, d.op));
                self.emit(&format!("store i64 {}, ptr {}", t, slot));
            }
            StmtKind::Assign { name, value, .. }
                if matches!(self.vars.get(name), Some((_, Type::Str)))
                    && partes_do_fim(name, value).is_some() =>
            {
                // s += a + b + c vira s += a; s += b; s += c: o runtime só
                // cresce no lugar o último texto que juntou, e montar a + b + c
                // antes faria o s inteiro ser copiado (veja nyx_str_junta)
                let (slot, _) = self.vars[name].clone();
                for p in partes_do_fim(name, value).unwrap() {
                    let v = self.expr(p);
                    let (s0, r) = (self.new_tmp(), self.new_tmp());
                    self.emit(&format!("{} = load %nyx.str, ptr {}", s0, slot));
                    self.emit(&format!(
                        "{} = call %nyx.str @nyx_str_concat(%nyx.str {}, %nyx.str {})",
                        r, s0, v.op
                    ));
                    self.emit(&format!("store %nyx.str {}, ptr {}", r, slot));
                }
            }
            StmtKind::Assign { name, value, .. } => {
                let v = self.expr(value);
                let (slot, ty) = self.vars[name].clone();
                self.emit(&format!("store {} {}, ptr {}", llty(&ty), v.op, slot));
            }
            StmtKind::Expr(e) => {
                self.expr(e);
            }
            StmtKind::IndexAssign {
                target,
                index,
                op,
                value,
            } => self.index_assign(target, index, *op, value, s.line),
            StmtKind::FieldAssign {
                target,
                field,
                op,
                value,
            } => self.field_assign(target, field, *op, value, s.line),
            StmtKind::Match { value, cases } => self.match_stmt(value, cases),
            StmtKind::For { var, iter, body } => self.for_stmt(var, iter, body, s.line),
            StmtKind::Pass => {}
            StmtKind::If {
                branches,
                else_body,
            } if self.contagem(branches, else_body).is_some() => {
                let c = self.contagem(branches, else_body).unwrap();
                self.gera_contagem(c);
            }
            StmtKind::If {
                branches,
                else_body,
            } if self.if_simples(branches, else_body).is_some() => {
                let (nome, sim, nao) = self.if_simples(branches, else_body).unwrap();
                self.if_select(&branches[0].0, &nome, sim, nao);
            }
            StmtKind::If {
                branches,
                else_body,
            } => {
                let end = self.new_label("endif");
                for (cond, body) in branches {
                    let c = self.expr(cond);
                    let then = self.new_label("then");
                    let next = self.new_label("else");
                    self.terminate(&format!("br i1 {}, label %{}, label %{}", c.op, then, next));
                    self.start_block(&then);
                    self.block(body);
                    self.branch_to(&end);
                    self.start_block(&next);
                }
                if let Some(b) = else_body {
                    self.block(b);
                }
                self.branch_to(&end);
                self.start_block(&end);
            }
            StmtKind::While { cond, body } => {
                let vars = &self.vars;
                let tipo = |n: &str| vars.get(n).map(|(_, t)| t.clone());
                let contador = rapido::contador_while(cond, body, &tipo);
                if self.rapido.is_none()
                    && self.ponteiros.is_none()
                    && let Some(p) = ponteiros::detecta(cond, body, &tipo)
                {
                    self.while_ponteiros(cond, body, p);
                } else if self.rapido.is_none()
                    && let Some(w) = contador
                    && let Some(plano) = self.planeja(&w.var, &body[..body.len() - 1], false)
                {
                    self.while_rapido(cond, body, &w, plano);
                } else {
                    self.while_normal(cond, body);
                }
            }
            StmtKind::Return(value) => {
                if self.is_main {
                    self.terminate("ret i32 0");
                    return;
                }
                match value {
                    Some(e) => {
                        let v = self.expr(e);
                        self.terminate(&format!("ret {} {}", llty(&v.ty), v.op));
                    }
                    None => self.terminate("ret void"),
                }
            }
            StmtKind::Break => {
                let end = self.loops.last().unwrap().1.clone();
                self.terminate(&format!("br label %{}", end));
            }
            StmtKind::Continue => {
                let test = self.loops.last().unwrap().0.clone();
                self.terminate(&format!("br label %{}", test));
            }
        }
    }

    fn ty_of(&self, e: &Expr) -> Type {
        self.checked.expr_types[e.id].clone()
    }

    fn expr(&mut self, e: &Expr) -> Val {
        let ty = self.ty_of(e);
        match &e.kind {
            ExprKind::Int(v) => Val {
                op: v.to_string(),
                ty,
            },
            ExprKind::Float(v) => Val {
                op: format!("0x{:016X}", v.to_bits()),
                ty,
            },
            ExprKind::Bool(b) => Val {
                op: if *b { "true" } else { "false" }.into(),
                ty,
            },
            ExprKind::Str(s) => Val {
                op: self.texto_fixo(s),
                ty,
            },
            ExprKind::Var(name) => {
                let (slot, vty) = self.vars[name].clone();
                let t = self.new_tmp();
                self.emit(&format!("{} = load {}, ptr {}", t, llty(&vty), slot));
                Val { op: t, ty: vty }
            }
            ExprKind::Unary(op, inner) => {
                let v = self.expr(inner);
                let t = self.new_tmp();
                match (op, &v.ty) {
                    (UnOp::Neg, Type::F64) => self.emit(&format!("{} = fneg double {}", t, v.op)),
                    (UnOp::Neg, _) => self.emit(&format!(
                        "{} = call i64 @nyx_neg_i64(i64 {}, i64 {})",
                        t, v.op, e.line
                    )),
                    (UnOp::Not, _) => self.emit(&format!("{} = xor i1 {}, true", t, v.op)),
                    // ~x: inverter todos os bits é o mesmo que xor com -1 (todos os bits em 1)
                    (UnOp::BitNot, _) => self.emit(&format!("{} = xor i64 {}, -1", t, v.op)),
                }
                Val { op: t, ty }
            }
            ExprKind::Binary(op @ (BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Shl), l, r)
                if self.sem_conferir(e) =>
            {
                // cópia rápida: o resultado cabe (rapido::faixa), sem conferir
                let a = self.expr(l);
                let b = self.expr(r);
                let f = match op {
                    BinOp::Add => "add",
                    BinOp::Sub => "sub",
                    BinOp::Mul => "mul",
                    _ => "shl",
                };
                let t = self.new_tmp();
                self.emit(&format!("{} = {} nsw i64 {}, {}", t, f, a.op, b.op));
                Val { op: t, ty }
            }
            ExprKind::Binary(op, l, r) => self.binary(*op, l, r, ty, e.line),
            ExprKind::Call(name, args) => self.call(e.id, e.line, name, args, ty),
            ExprKind::Index(value, index) if matches!(self.ty_of(value), Type::Dict(..)) => {
                let d = self.expr(value);
                let k = self.expr(index);
                let slot = self.dict_call("get", &d.op, &k, Some(e.line));
                let t = self.new_tmp();
                self.emit(&format!("{} = load {}, ptr {}", t, llty(&ty), slot));
                Val { op: t, ty }
            }
            ExprKind::Dict(pairs) => {
                let Type::Dict(kt, vt) = &ty else {
                    unreachable!()
                };
                let d = self.new_tmp();
                self.emit(&format!(
                    "{} = call ptr @nyx_dict_new(i64 {}, i64 {})",
                    d,
                    (**kt == Type::Str) as u8,
                    item_size(vt)
                ));
                let lt = llty(vt);
                for (k, v) in pairs {
                    let k = self.expr(k);
                    let v = self.expr(v);
                    let slot = self.dict_call("put", &d, &k, None);
                    self.emit(&format!("store {} {}, ptr {}", lt, v.op, slot));
                }
                Val { op: d, ty }
            }
            ExprKind::Index(value, index) if self.ty_of(value) != Type::Str => {
                // item de lista: calcula o endereço e lê o valor de lá
                let slot = self.slot_lista(value, index, &ty, e.line);
                let t = self.new_tmp();
                self.carrega_item(&t, llty(&ty), &slot);
                Val { op: t, ty }
            }
            ExprKind::Index(value, index) => {
                let s = self.expr(value);
                let i = self.indice(index);
                let t = self.new_tmp();
                self.emit(&format!(
                    "{} = call %nyx.str @nyx_str_index{}(%nyx.str {}, i64 {}, i64 {})",
                    t, i.fim, s.op, i.op, e.line
                ));
                Val { op: t, ty }
            }
            ExprKind::Slice(value, start, end) => {
                let s = self.expr(value);
                // lado que falta: valor 0 e marca false
                let side = |g: &mut Self, x: &Option<Box<Expr>>| match x {
                    Some(x) => (g.expr(x).op, "true"),
                    None => ("0".to_string(), "false"),
                };
                let (a, tem_a) = side(self, start);
                let (b, tem_b) = side(self, end);
                let t = self.new_tmp();
                self.emit(&format!(
                    "{} = call %nyx.str @nyx_str_slice(%nyx.str {}, i64 {}, i1 {}, i64 {}, i1 {})",
                    t, s.op, a, tem_a, b, tem_b
                ));
                Val { op: t, ty }
            }
            ExprKind::List(items) => self.list_literal(items, ty),
            ExprKind::Field(..) if self.checked.variants.contains_key(&e.id) => {
                self.make_variant(e.id, &[], ty)
            }
            ExprKind::Method(_, _, args) if self.checked.variants.contains_key(&e.id) => {
                self.make_variant(e.id, args, ty)
            }
            ExprKind::Method(obj, name, args) => self.method(obj, name, args, ty, e.line),
            ExprKind::Field(obj, field) => {
                let s = self.expr(obj);
                let slot = self.field_slot(&s, field);
                let t = self.new_tmp();
                self.emit(&format!(
                    "{} = load {}, ptr {}{}",
                    t,
                    llty(&ty),
                    slot,
                    TB_CAMPO
                ));
                Val { op: t, ty }
            }
        }
    }

    /// Variantes do enum `name`.
    fn enum_def(&self, name: &str) -> Option<&'a EnumDef> {
        self.checked.enums.iter().find(|en| en.name == name)
    }

    /// Token.Mais (a constante) ou Token.Numero(3) (memória nova com a
    /// etiqueta e os campos).
    fn make_variant(&mut self, id: usize, args: &[Expr], ty: Type) -> Val {
        let (en, k) = self.checked.variants[&id].clone();
        let v = &self.enum_def(&en).unwrap().variants[k].0;
        if args.is_empty() {
            return Val {
                op: variant_const(&en, v),
                ty,
            };
        }
        let vt = variant_ty(&en, v);
        let vals: Vec<Val> = args.iter().map(|a| self.expr(a)).collect();
        let fim = self.new_tmp();
        let tam = self.new_tmp();
        let p = self.new_tmp();
        self.emit(&format!("{} = getelementptr {}, ptr null, i32 1", fim, vt));
        self.emit(&format!("{} = ptrtoint ptr {} to i64", tam, fim));
        self.emit(&format!("{} = call ptr @nyx_aloca(i64 {})", p, tam));
        // a etiqueta fica no começo: o mesmo lugar em todas as variantes
        self.emit(&format!("store i64 {}, ptr {}", k, p));
        for (i, val) in vals.iter().enumerate() {
            let f = self.new_tmp();
            self.emit(&format!(
                "{} = getelementptr {}, ptr {}, i32 0, i32 {}",
                f,
                vt,
                p,
                i + 1
            ));
            self.emit(&format!("store {} {}, ptr {}", llty(&val.ty), val.op, f));
        }
        Val { op: p, ty }
    }

    /// match: testa os casos em ordem; o primeiro que combina roda e sai.
    /// Com enum, compara a etiqueta (um número); o LLVM transforma a fila de
    /// comparações num `switch`, que pula direto para o caso certo.
    fn match_stmt(&mut self, value: &Expr, cases: &[Case]) {
        let v = self.expr(value);
        let en = match &v.ty {
            Type::Named(n) => self.enum_def(n),
            _ => None,
        };
        let tag = en.map(|_| {
            let t = self.new_tmp();
            self.emit(&format!("{} = load i64, ptr {}", t, v.op));
            t
        });
        let end = self.new_label("fim_match");
        for case in cases {
            let body = self.new_label("caso");
            let next = self.new_label("proximo");
            if case.pats.iter().any(|p| matches!(p, Pattern::Any)) {
                self.terminate(&format!("br label %{}", body));
            } else {
                let mut cond: Option<String> = None;
                for pat in &case.pats {
                    let test = self.pattern_test(&v, tag.as_deref(), en, pat);
                    cond = Some(match cond {
                        None => test,
                        Some(c) => {
                            let t = self.new_tmp();
                            self.emit(&format!("{} = or i1 {}, {}", t, c, test));
                            t
                        }
                    });
                }
                self.terminate(&format!(
                    "br i1 {}, label %{}, label %{}",
                    cond.unwrap(),
                    body,
                    next
                ));
            }
            self.start_block(&body);
            // case Token.Numero(v): copia os campos para as variáveis
            if let [Pattern::Variant { variant, binds, .. }] = case.pats.as_slice() {
                let en = en.unwrap();
                let vt = variant_ty(&en.name, variant);
                let fields = &en.variants.iter().find(|x| x.0 == *variant).unwrap().1;
                for (i, (b, (_, ft))) in binds.iter().zip(fields).enumerate() {
                    if b == "_" {
                        continue;
                    }
                    let p = self.new_tmp();
                    let x = self.new_tmp();
                    self.emit(&format!(
                        "{} = getelementptr {}, ptr {}, i32 0, i32 {}",
                        p,
                        vt,
                        v.op,
                        i + 1
                    ));
                    self.emit(&format!("{} = load {}, ptr {}", x, llty(ft), p));
                    let slot = self.vars[b].0.clone();
                    self.emit(&format!("store {} {}, ptr {}", llty(ft), x, slot));
                }
            }
            self.block(&case.body);
            self.branch_to(&end);
            self.start_block(&next);
        }
        self.branch_to(&end);
        self.start_block(&end);
    }

    /// for var in iter: um contador i que anda de início a fim. Em range, i é
    /// o próprio número; em listas, textos e dicionários, i é a posição do
    /// item. A variável recebe uma cópia de i (ou do item) a cada volta, então
    /// mudá-la dentro do corpo não muda a contagem.
    fn for_stmt(&mut self, var: &str, iter: &Expr, body: &[Stmt], line: usize) {
        // O que é calculado uma vez só, antes do laço: (início, fim, passo) do
        // range, ou a coleção.
        let mut range: Option<(String, String, String)> = None;
        let mut coll: Option<Val> = None;
        match &iter.kind {
            ExprKind::Call(name, args) if name == "range" => {
                let vals: Vec<String> = args.iter().map(|a| self.expr(a).op).collect();
                let (a, b, step) = match vals.as_slice() {
                    [b] => ("0".to_string(), b.clone(), "1".to_string()),
                    [a, b] => (a.clone(), b.clone(), "1".to_string()),
                    [a, b, step] => {
                        let zero = self.new_tmp();
                        let ok = self.new_label("passo_ok");
                        let erro = self.new_label("passo_zero");
                        self.emit(&format!("{} = icmp eq i64 {}, 0", zero, step));
                        self.terminate(&format!("br i1 {}, label %{}, label %{}", zero, erro, ok));
                        self.start_block(&erro);
                        self.emit(&format!("call void @nyx_erro_range_passo(i64 {})", line));
                        self.terminate("unreachable");
                        self.start_block(&ok);
                        (a.clone(), b.clone(), step.clone())
                    }
                    _ => unreachable!("o verificador garante 1 a 3 números"),
                };
                range = Some((a, b, step));
            }
            _ => coll = Some(self.expr(iter)),
        }
        // for ch in texto: o texto não muda, então o laço é um range de 0 a
        // len(s) (que pode usar o laço rápido, com acumuladores conferidos
        // uma vez só); o laço abre o texto uma vez (veja laco)
        if let Some(c) = &coll
            && c.ty == Type::Str
            && self.rapido.is_none()
        {
            let n = self.new_tmp();
            self.emit(&format!(
                "{} = call i64 @nyx_texto_tam(%nyx.str {})",
                n, c.op
            ));
            range = Some(("0".to_string(), n.clone(), "1".to_string()));
            // a variável do laço rápido é o índice, que o corpo não vê
            if let Some(plano) = self.planeja("#indice", body, true) {
                let (ok, listas) = self.confere_rapido(&plano, "0", &n, None, Vec::new());
                let rapido_l = self.new_label("laco_rapido");
                let lento_l = self.new_label("laco_lento");
                let fim = self.new_label("fim_laco");
                self.terminate(&format!(
                    "br i1 {}, label %{}, label %{}",
                    ok, rapido_l, lento_l
                ));
                self.start_block(&rapido_l);
                self.rapido = Some(Rapido {
                    var: "#indice".to_string(),
                    plano,
                    listas,
                });
                self.laco(var, range.clone(), coll.clone(), body, true);
                self.rapido = None;
                self.branch_to(&fim);
                self.start_block(&lento_l);
                self.laco(var, range, coll, body, false);
                self.branch_to(&fim);
                self.start_block(&fim);
                return;
            }
            self.laco(var, range, coll, body, false);
            return;
        }
        // Duas voltas ao mesmo tempo (veja intercala.rs): range de passo 1.
        if let Some((a, b, _)) = &range
            && matches!(&iter.kind, ExprKind::Call(_, args) if args.len() <= 2)
            && self.rapido.is_none()
            && self.ponteiros.is_none()
            && self.contadores_seguros.is_empty()
        {
            let vars = &self.vars;
            let tipo_var = |n: &str| vars.get(n).map(|v| v.1.clone());
            let tipo = |e: &Expr| self.ty_of(e);
            let sigs = &self.checked.sigs;
            let eh_funcao = |n: &str| sigs.contains_key(n);
            if let Some(it) = intercala::detecta(var, body, &tipo_var, &tipo, &eh_funcao) {
                let (a, b) = (a.clone(), b.clone());
                self.for_intercalado(var, &a, &b, body, &it);
                return;
            }
        }
        // Laço rápido (veja rapido.rs): range de 1 ou 2 números (passo 1).
        if let Some((a, b, _)) = &range
            && matches!(&iter.kind, ExprKind::Call(_, args) if args.len() <= 2)
            && self.rapido.is_none()
            && let Some(plano) = self.planeja(var, body, true)
        {
            let (a, b) = (a.clone(), b.clone());
            let (ok, listas) = self.confere_rapido(&plano, &a, &b, None, Vec::new());
            let rapido_l = self.new_label("laco_rapido");
            let lento_l = self.new_label("laco_lento");
            let fim = self.new_label("fim_laco");
            self.terminate(&format!(
                "br i1 {}, label %{}, label %{}",
                ok, rapido_l, lento_l
            ));
            self.start_block(&rapido_l);
            self.rapido = Some(Rapido {
                var: var.to_string(),
                plano,
                listas,
            });
            self.laco(var, range.clone(), None, body, true);
            self.rapido = None;
            self.branch_to(&fim);
            self.start_block(&lento_l);
            self.laco(var, range, None, body, false);
            self.branch_to(&fim);
            self.start_block(&fim);
            return;
        }
        self.laco(var, range, coll, body, false);
    }

    /// `for var in range(a, b)` com duas voltas ao mesmo tempo (veja
    /// intercala.rs). A volta x usa as variáveis de sempre; a volta x + 1,
    /// cópias delas. Depois de cada par, as cópias voltam para as variáveis
    /// de sempre (que ficam com os valores da última volta). Sobrando uma
    /// volta no fim, ela roda sozinha, como sempre.
    fn for_intercalado(
        &mut self,
        var: &str,
        a: &str,
        b: &str,
        body: &[Stmt],
        it: &intercala::Intercala,
    ) {
        let (xs, xt) = self.vars[var].clone();
        // as cópias da volta x + 1
        let mut copia: Vec<(String, (String, Type))> = Vec::new();
        for n in std::iter::once(var.to_string())
            .chain(it.locais.iter().cloned())
            .chain(it.so_corpo.iter().cloned())
        {
            let t = self.vars[&n].1.clone();
            let slot = self.nova_local(&t);
            copia.push((n, (slot, t)));
        }
        let rodou = self.nova_local(&Type::Bool);
        self.contadores_seguros = it.contadores.clone();
        let cab = self.new_label("par");
        let par = self.new_label("par_corpo");
        let cauda = self.new_label("par_cauda");
        let fim = self.new_label("fim_par");
        let passo = self.new_label("par_passo");
        let pre_bl = self.cur_block.clone();
        self.terminate(&format!("br label %{}", cab));
        self.start_block(&cab);
        let (i, i2) = (self.new_tmp(), self.new_tmp());
        self.emit(&format!(
            "{} = phi i64 [ {}, %{} ], [ {}, %{} ]",
            i, a, pre_bl, i2, passo
        ));
        let (c1, i1, c2) = (self.new_tmp(), self.new_tmp(), self.new_tmp());
        self.emit(&format!("{} = icmp slt i64 {}, {}", c1, i, b));
        let tem_par = self.new_label("par_tem");
        self.terminate(&format!("br i1 {}, label %{}, label %{}", c1, tem_par, fim));
        self.start_block(&tem_par);
        // i < b: i + 1 cabe
        self.emit(&format!("{} = add nsw i64 {}, 1", i1, i));
        self.emit(&format!("{} = icmp slt i64 {}, {}", c2, i1, b));
        self.terminate(&format!("br i1 {}, label %{}, label %{}", c2, par, cauda));
        // o par: x = i (variáveis de sempre) e x + 1 (cópias)
        self.start_block(&par);
        let lt = llty(&xt);
        self.emit(&format!("store {} {}, ptr {}", lt, i, xs));
        self.emit(&format!("store {} {}, ptr {}", lt, i1, copia[0].1.0));
        self.emit(&format!("store i1 false, ptr {}", rodou));
        let originais = self.troca_vars(&copia);
        let copias = self.troca_vars(&originais);
        // (troca_vars devolve o que estava antes: agora vars tem as
        // originais de novo, e `copias` são as entradas das cópias)
        self.block(it.pre);
        let orig2 = self.troca_vars(&copias);
        self.block(it.pre);
        self.troca_vars(&orig2);
        // as duas juntas, enquanto as duas continuam
        let junto = self.new_label("par_junto");
        let junto_2 = self.new_label("par_junto_2");
        let junto_corpo = self.new_label("par_junto_corpo");
        let sozinha = self.new_label("par_sozinha");
        self.branch_to(&junto);
        self.start_block(&junto);
        let ca = self.expr(it.cond).op;
        self.terminate(&format!(
            "br i1 {}, label %{}, label %{}",
            ca, junto_2, sozinha
        ));
        self.start_block(&junto_2);
        let orig3 = self.troca_vars(&copias);
        let cb = self.expr(it.cond).op;
        self.troca_vars(&orig3);
        self.terminate(&format!(
            "br i1 {}, label %{}, label %{}",
            cb, junto_corpo, sozinha
        ));
        self.start_block(&junto_corpo);
        self.block(it.corpo);
        let orig4 = self.troca_vars(&copias);
        self.emit(&format!("store i1 true, ptr {}", rodou));
        self.block(it.corpo);
        self.troca_vars(&orig4);
        self.branch_to(&junto);
        // cada uma termina sozinha
        self.start_block(&sozinha);
        self.while_sozinho(it.cond, it.corpo, None);
        let orig5 = self.troca_vars(&copias);
        self.while_sozinho(it.cond, it.corpo, Some(&rodou));
        self.troca_vars(&orig5);
        // pos de x, depois de x + 1
        self.block(it.pos);
        let orig6 = self.troca_vars(&copias);
        self.block(it.pos);
        self.troca_vars(&orig6);
        // as variáveis de sempre ficam com os valores de x + 1
        let r = self.new_tmp();
        self.emit(&format!("{} = load i1, ptr {}", r, rodou));
        for (n, (slot, t)) in &copias {
            let lt = llty(t);
            let orig = self.vars[n].0.clone();
            let v = self.new_tmp();
            self.emit(&format!("{} = load {}, ptr {}", v, lt, slot));
            if it.so_corpo.contains(n) {
                // só se o while de x + 1 rodou; senão, fica a de x
                let (o, s2) = (self.new_tmp(), self.new_tmp());
                self.emit(&format!("{} = load {}, ptr {}", o, lt, orig));
                self.emit(&format!(
                    "{} = select i1 {}, {} {}, {} {}",
                    s2, r, lt, v, lt, o
                ));
                self.emit(&format!("store {} {}, ptr {}", lt, s2, orig));
            } else {
                self.emit(&format!("store {} {}, ptr {}", lt, v, orig));
            }
        }
        self.branch_to(&passo);
        self.start_block(&passo);
        // i + 1 < b: i + 2 cabe
        self.emit(&format!("{} = add nsw i64 {}, 2", i2, i));
        self.terminate(&format!("br label %{}", cab));
        // sobrou uma volta: sozinha, como sempre
        self.start_block(&cauda);
        self.emit(&format!("store {} {}, ptr {}", lt, i, xs));
        self.loops.push((fim.clone(), fim.clone()));
        self.block(body);
        self.loops.pop();
        self.branch_to(&fim);
        self.start_block(&fim);
        self.contadores_seguros.clear();
    }

    /// Troca as entradas de `vars` pelas dadas; devolve as que estavam.
    fn troca_vars(&mut self, novas: &[(String, (String, Type))]) -> Vec<(String, (String, Type))> {
        novas
            .iter()
            .map(|(n, e)| {
                let velho = self
                    .vars
                    .insert(n.clone(), e.clone())
                    .expect("variável existe");
                (n.clone(), velho)
            })
            .collect()
    }

    /// while sem break nem continue (o de um laço intercalado); se `rodou`,
    /// marca nela que o corpo rodou.
    fn while_sozinho(&mut self, cond: &Expr, corpo: &[Stmt], rodou: Option<&str>) {
        let test = self.new_label("sozinho");
        let body_l = self.new_label("sozinho_corpo");
        let end = self.new_label("fim_sozinho");
        self.branch_to(&test);
        self.start_block(&test);
        let c = self.expr(cond);
        self.terminate(&format!(
            "br i1 {}, label %{}, label %{}",
            c.op, body_l, end
        ));
        self.start_block(&body_l);
        if let Some(r) = rodou {
            self.emit(&format!("store i1 true, ptr {}", r));
        }
        self.block(corpo);
        self.branch_to(&test);
        self.start_block(&end);
    }

    /// O laço em si, depois de calculado o range ou a coleção. `rapido`: a
    /// cópia rápida, em que o range tem passo 1 e foi conferido antes.
    fn laco(
        &mut self,
        var: &str,
        range: Option<(String, String, String)>,
        coll: Option<Val>,
        body: &[Stmt],
        rapido: bool,
    ) {
        let (slot, vty) = self.vars[var].clone();
        let lt = llty(&vty);
        let test = self.new_label("for");
        let corpo = self.new_label("for_corpo");
        let passo = self.new_label("for_passo");
        let end = self.new_label("fim_for");
        let (i, i2) = (self.new_tmp(), self.new_tmp());
        let (start, step) = match &range {
            Some((a, _, s)) => (a.clone(), s.clone()),
            None => ("0".to_string(), "1".to_string()),
        };
        // texto: aberto uma vez, antes do laço (a forma curta vai para buf)
        let bytes_texto = match &coll {
            Some(c) if c.ty == Type::Str => {
                let buf = self.nova_local(&Type::I64);
                let p = self.new_tmp();
                self.emit(&format!(
                    "{} = call ptr @nyx_texto_abre(%nyx.str {}, ptr {})",
                    p, c.op, buf
                ));
                Some(p)
            }
            _ => None,
        };
        let pre = self.cur_block.clone();
        self.terminate(&format!("br label %{}", test));
        self.start_block(&test);
        self.emit(&format!(
            "{} = phi i64 [ {}, %{} ], [ {}, %{} ]",
            i, start, pre, i2, passo
        ));
        // Ainda tem volta? range: i < fim (ou i > fim, com passo negativo).
        // Coleções: i < tamanho, lido a cada volta (a lista pode crescer).
        let cond = self.new_tmp();
        match (&range, &coll) {
            (Some((_, b, _)), _) if rapido => {
                self.emit(&format!("{} = icmp slt i64 {}, {}", cond, i, b));
            }
            (Some((_, b, s)), _) => {
                let (pos, lt_, gt_) = (self.new_tmp(), self.new_tmp(), self.new_tmp());
                self.emit(&format!("{} = icmp sgt i64 {}, 0", pos, s));
                self.emit(&format!("{} = icmp slt i64 {}, {}", lt_, i, b));
                self.emit(&format!("{} = icmp sgt i64 {}, {}", gt_, i, b));
                self.emit(&format!(
                    "{} = select i1 {}, i1 {}, i1 {}",
                    cond, pos, lt_, gt_
                ));
            }
            (None, Some(c)) => {
                let n = self.new_tmp();
                match &c.ty {
                    Type::Str => self.emit(&format!(
                        "{} = call i64 @nyx_texto_tam(%nyx.str {})",
                        n, c.op
                    )),
                    // dicionário: o tamanho é o primeiro campo
                    Type::Dict(..) => self.emit(&format!("{} = load i64, ptr {}", n, c.op)),
                    _ => {
                        let pn = self.new_tmp();
                        self.emit(&format!(
                            "{} = getelementptr %nyx.list, ptr {}, i32 0, i32 1",
                            pn, c.op
                        ));
                        self.emit(&format!("{} = load i64, ptr {}{}", n, pn, TB_TAM_LE));
                    }
                }
                self.emit(&format!("{} = icmp slt i64 {}, {}", cond, i, n));
            }
            _ => unreachable!(),
        }
        self.terminate(&format!("br i1 {}, label %{}, label %{}", cond, corpo, end));
        self.start_block(&corpo);
        // o valor desta volta
        let x = match &coll {
            None => i.clone(),
            Some(c) => {
                let x = self.new_tmp();
                match &c.ty {
                    Type::Str => {
                        // 0 <= i < len(s): o byte existe
                        let p = bytes_texto.clone().expect("texto aberto antes do laço");
                        let (q, b8, b) = (self.new_tmp(), self.new_tmp(), self.new_tmp());
                        self.emit(&format!(
                            "{} = getelementptr inbounds i8, ptr {}, i64 {}",
                            q, p, i
                        ));
                        self.emit(&format!("{} = load i8, ptr {}", b8, q));
                        self.emit(&format!("{} = zext i8 {} to i64", b, b8));
                        self.emit(&format!("{} = call %nyx.str @nyx_texto_um(i64 {})", x, b));
                    }
                    Type::Dict(..) => {
                        let kp = self.new_tmp();
                        self.emit(&format!(
                            "{} = call ptr @nyx_dict_key_at(ptr {}, i64 {})",
                            kp, c.op, i
                        ));
                        self.emit(&format!("{} = load {}, ptr {}", x, lt, kp));
                    }
                    _ => {
                        let (dados, p) = (self.new_tmp(), self.new_tmp());
                        self.emit(&format!("{} = load ptr, ptr {}{}", dados, c.op, TB_DADOS));
                        self.emit(&format!(
                            "{} = getelementptr {}, ptr {}, i64 {}",
                            p, lt, dados, i
                        ));
                        self.carrega_item(&x, lt, &p);
                    }
                }
                x
            }
        };
        self.emit(&format!("store {} {}, ptr {}", lt, x, slot));
        if let Some((_, _, step)) = &range {
            self.adianta(var, &i, step, body);
        }
        // continue vai para o passo (não para o teste), para o contador andar
        self.loops.push((passo.clone(), end.clone()));
        self.block(body);
        self.loops.pop();
        self.branch_to(&passo);
        self.start_block(&passo);
        if rapido {
            // i < fim <= contador_max + 1 <= 2^62 + 1: i + 1 cabe
            self.emit(&format!("{} = add nsw i64 {}, 1", i2, i));
            self.terminate(&format!("br label %{}", test));
        } else if range.is_some() {
            // O próximo valor não cabe no int: ele já passou do fim do range
            // (que cabe), então o laço acaba. Sem isso, o contador daria a
            // volta para o outro lado e o laço não terminaria.
            let (r, estourou) = (self.new_tmp(), self.new_tmp());
            self.emit(&format!(
                "{} = call {{ i64, i1 }} @llvm.sadd.with.overflow.i64(i64 {}, i64 {})",
                r, i, step
            ));
            self.emit(&format!("{} = extractvalue {{ i64, i1 }} {}, 0", i2, r));
            self.emit(&format!(
                "{} = extractvalue {{ i64, i1 }} {}, 1",
                estourou, r
            ));
            self.terminate(&format!(
                "br i1 {}, label %{}, label %{}",
                estourou, end, test
            ));
        } else {
            self.emit(&format!("{} = add i64 {}, {}", i2, i, step));
            self.terminate(&format!("br label %{}", test));
        }
        self.start_block(&end);
    }

    /// Adianta as buscas em dicionários grandes das próximas voltas (veja
    /// adianta.rs): a entrada da chave de daqui a @nyx_adianta_perto voltas
    /// e o lugar da de daqui a @nyx_adianta_longe. `i` é o valor desta volta.
    fn adianta(&mut self, var: &str, i: &str, step: &str, body: &[Stmt]) {
        let buscas = adianta::buscas(var, body, &|n| self.vars.get(n).map(|v| v.1.clone()));
        if buscas.is_empty() {
            return;
        }
        // A distância vem de uma variável global (que o LLVM não sabe ser
        // fixa), lida dentro do bloco do prefetch. Com um número fixo, ele
        // criava contadores a mais (i + 20, i + 40) e adiantava parte das
        // contas para antes do teste: num dicionário pequeno, toda volta
        // pagava por elas (bench: 10% mais lento).
        let futuro = |g: &mut Self, global: &str| {
            let (v, dp, f) = (g.new_tmp(), g.new_tmp(), g.new_tmp());
            g.emit(&format!("{} = load i64, ptr {}", v, global));
            g.emit(&format!("{} = mul i64 {}, {}", dp, step, v));
            g.emit(&format!("{} = add i64 {}, {}", f, i, dp));
            f
        };
        for b in buscas {
            // as contas das chaves ficam depois do teste: num dicionário
            // pequeno, a volta só paga o teste
            let (slot, _) = self.vars[&b.dict].clone();
            let (d, vale) = (self.new_tmp(), self.new_tmp());
            self.emit(&format!("{} = load ptr, ptr {}", d, slot));
            self.emit(&format!("{} = call i1 @nyx_dict_grande(ptr {})", vale, d));
            let pede = self.new_label("adianta");
            let segue = self.new_label("adianta_fim");
            self.terminate(&format!(
                "br i1 {}, label %{}, label %{}",
                vale, pede, segue
            ));
            self.start_block(&pede);
            let perto = futuro(self, "@nyx_adianta_perto");
            let longe = futuro(self, "@nyx_adianta_longe");
            let k1 = self.conta_solta(&b.chave, var, &perto);
            let k2 = self.conta_solta(&b.chave, var, &longe);
            self.emit(&format!(
                "call void @nyx_dict_adianta(ptr {}, i64 {}, i64 {})",
                d, k1, k2
            ));
            self.branch_to(&segue);
            self.start_block(&segue);
        }
    }

    /// A conta e (de adianta::buscas) com `var` valendo `valor_i`, sem conferir
    /// estouro: o resultado só serve de palpite para um prefetch. Divisões
    /// só por número fixo, que não é 0 nem -1 (adianta::buscas garante).
    fn conta_solta(&mut self, e: &Expr, var: &str, valor_i: &str) -> String {
        match &e.kind {
            ExprKind::Int(c) => c.to_string(),
            ExprKind::Var(n) if n == var => valor_i.to_string(),
            ExprKind::Var(n) => {
                let (slot, _) = self.vars[n].clone();
                let t = self.new_tmp();
                self.emit(&format!("{} = load i64, ptr {}", t, slot));
                t
            }
            ExprKind::Unary(op, x) => {
                let x = self.conta_solta(x, var, valor_i);
                let t = self.new_tmp();
                match op {
                    UnOp::Neg => self.emit(&format!("{} = sub i64 0, {}", t, x)),
                    _ => self.emit(&format!("{} = xor i64 {}, -1", t, x)),
                }
                t
            }
            ExprKind::Binary(op, l, r) => {
                let a = self.conta_solta(l, var, valor_i);
                let b = self.conta_solta(r, var, valor_i);
                let t = self.new_tmp();
                let inst = match op {
                    BinOp::Add => "add",
                    BinOp::Sub => "sub",
                    BinOp::Mul => "mul",
                    BinOp::BitAnd => "and",
                    BinOp::BitOr => "or",
                    BinOp::BitXor => "xor",
                    BinOp::Div => "sdiv",
                    BinOp::Rem => "srem",
                    BinOp::Shl => "shl",
                    BinOp::Shr => "ashr",
                    BinOp::FloorDiv => {
                        // como @nyx_floordiv_i64, sem conferir (b é fixo)
                        let (q, rr, x, neg, aj, m1) = (
                            self.new_tmp(),
                            self.new_tmp(),
                            self.new_tmp(),
                            self.new_tmp(),
                            self.new_tmp(),
                            self.new_tmp(),
                        );
                        self.emit(&format!("{} = sdiv i64 {}, {}", q, a, b));
                        self.emit(&format!("{} = srem i64 {}, {}", rr, a, b));
                        self.emit(&format!("{} = xor i64 {}, {}", x, rr, b));
                        self.emit(&format!("{} = icmp slt i64 {}, 0", neg, x));
                        let tem = self.new_tmp();
                        self.emit(&format!("{} = icmp ne i64 {}, 0", tem, rr));
                        self.emit(&format!("{} = and i1 {}, {}", aj, tem, neg));
                        self.emit(&format!("{} = sext i1 {} to i64", m1, aj));
                        self.emit(&format!("{} = add i64 {}, {}", t, q, m1));
                        return t;
                    }
                    _ => unreachable!("adianta::buscas só aceita essas operações"),
                };
                self.emit(&format!("{} = {} i64 {}, {}", t, inst, a, b));
                t
            }
            _ => unreachable!("adianta::buscas só aceita contas de int"),
        }
    }

    /// Laço de dois ponteiros (veja ponteiros.rs): se i >= 0 e j < len(L)
    /// para cada lista L na entrada, roda a cópia sem conferir os índices
    /// L[i], L[j] nem os passos; senão, o while comum.
    fn while_ponteiros(&mut self, cond: &Expr, body: &[Stmt], p: ponteiros::DoisPonteiros) {
        let (i0, j0) = (self.new_tmp(), self.new_tmp());
        let (si, sj) = (self.vars[&p.i].0.clone(), self.vars[&p.j].0.clone());
        self.emit(&format!("{} = load i64, ptr {}", i0, si));
        self.emit(&format!("{} = load i64, ptr {}", j0, sj));
        let mut ok = self.new_tmp();
        self.emit(&format!("{} = icmp sge i64 {}, 0", ok, i0));
        for l in &p.listas {
            let ls = self.vars[l].0.clone();
            let (lp, pn, n, c, e) = (
                self.new_tmp(),
                self.new_tmp(),
                self.new_tmp(),
                self.new_tmp(),
                self.new_tmp(),
            );
            self.emit(&format!("{} = load ptr, ptr {}", lp, ls));
            self.emit(&format!(
                "{} = getelementptr %nyx.list, ptr {}, i32 0, i32 1",
                pn, lp
            ));
            self.emit(&format!("{} = load i64, ptr {}{}", n, pn, TB_TAM_LE));
            self.emit(&format!("{} = icmp slt i64 {}, {}", c, j0, n));
            self.emit(&format!("{} = and i1 {}, {}", e, ok, c));
            ok = e;
        }
        let rapido_l = self.new_label("ponteiros");
        let lento_l = self.new_label("ponteiros_lento");
        let fim = self.new_label("fim_ponteiros");
        self.terminate(&format!(
            "br i1 {}, label %{}, label %{}",
            ok, rapido_l, lento_l
        ));
        self.start_block(&rapido_l);
        self.ponteiros = Some(p);
        self.while_normal(cond, body);
        self.ponteiros = None;
        self.branch_to(&fim);
        self.start_block(&lento_l);
        self.while_normal(cond, body);
        self.branch_to(&fim);
        self.start_block(&fim);
    }

    /// while comum: confere a condição antes de cada volta.
    fn while_normal(&mut self, cond: &Expr, body: &[Stmt]) {
        let test = self.new_label("while");
        let body_l = self.new_label("body");
        let end = self.new_label("endwhile");
        self.branch_to(&test);
        self.start_block(&test);
        let c = self.expr(cond);
        self.terminate(&format!(
            "br i1 {}, label %{}, label %{}",
            c.op, body_l, end
        ));
        self.start_block(&body_l);
        self.loops.push((test.clone(), end.clone()));
        self.block(body);
        self.loops.pop();
        self.branch_to(&test);
        self.start_block(&end);
    }

    /// while que é um contador (veja rapido::contador_while): `fim` e `passo`
    /// são calculados uma vez; se o contador fica em [0, contador_max] e o
    /// passo em [1, 2^31], roda a cópia rápida, sem conferir o `v += passo` nem o que o
    /// plano provou. Senão, o while comum. No fim, v tem o mesmo valor que
    /// teria no while comum: o primeiro que não passou na condição (ou o da
    /// volta em que um break saiu).
    fn while_rapido(
        &mut self,
        cond: &Expr,
        body: &[Stmt],
        w: &rapido::ContadorWhile,
        plano: Plano,
    ) {
        let slot = self.vars[&w.var].0.clone();
        let a = self.new_tmp();
        self.emit(&format!("{} = load i64, ptr {}", a, slot));
        let (e, eok) = self.expr_seguro(&w.fim);
        let (s, sok) = self.expr_seguro(&w.passo);
        // v <= fim é o mesmo que v < fim + 1 (se fim + 1 der a volta, b fica
        // negativo e a conferência a < b dá falso)
        let b = if w.menor_igual {
            let t = self.new_tmp();
            self.emit(&format!("{} = add i64 {}, 1", t, e));
            t
        } else {
            e
        };
        let (ok, listas) = self.confere_rapido(&plano, &a, &b, Some(&s), vec![eok, sok]);
        let rapido_l = self.new_label("while_rapido");
        let lento_l = self.new_label("while_lento");
        let fim = self.new_label("fim_while");
        self.terminate(&format!(
            "br i1 {}, label %{}, label %{}",
            ok, rapido_l, lento_l
        ));
        self.start_block(&rapido_l);
        self.rapido = Some(Rapido {
            var: w.var.clone(),
            plano,
            listas,
        });
        let test = self.new_label("wr_teste");
        let corpo = self.new_label("wr_corpo");
        let passo = self.new_label("wr_passo");
        let sai = self.new_label("wr_sai");
        let (i, i2, c) = (self.new_tmp(), self.new_tmp(), self.new_tmp());
        let pre = self.cur_block.clone();
        self.terminate(&format!("br label %{}", test));
        self.start_block(&test);
        self.emit(&format!(
            "{} = phi i64 [ {}, %{} ], [ {}, %{} ]",
            i, a, pre, i2, passo
        ));
        self.emit(&format!("{} = icmp slt i64 {}, {}", c, i, b));
        self.terminate(&format!("br i1 {}, label %{}, label %{}", c, corpo, sai));
        self.start_block(&corpo);
        self.emit(&format!("store i64 {}, ptr {}", i, slot));
        // break sai direto para o fim: v já tem o valor desta volta
        self.loops.push((passo.clone(), fim.clone()));
        self.block(&body[..body.len() - 1]);
        self.loops.pop();
        self.branch_to(&passo);
        self.start_block(&passo);
        // i < b <= 2^62 + 1 e passo <= 2^31: i + passo cabe
        self.emit(&format!("{} = add nsw i64 {}, {}", i2, i, s));
        self.terminate(&format!("br label %{}", test));
        self.start_block(&sai);
        self.emit(&format!("store i64 {}, ptr {}", i, slot));
        self.rapido = None;
        self.branch_to(&fim);
        self.start_block(&lento_l);
        self.while_normal(cond, body);
        self.branch_to(&fim);
        self.start_block(&fim);
    }

    fn planeja(&self, var: &str, body: &[Stmt], exige_ganho: bool) -> Option<Plano> {
        let vars = &self.vars;
        let tipo = |n: &str| vars.get(n).map(|(_, t)| t.clone());
        rapido::planeja(var, body, self.checked, &self.pure, &tipo, exige_ganho)
    }

    /// A conferência antes do laço rápido: um i1 que diz se a cópia rápida
    /// pode ser usada, e, por acesso a lista, o endereço dos itens e a base
    /// do índice. Nada aqui para o programa: uma conta que estoura só faz a
    /// conferência dar falso (e o laço normal mostra o erro, se chegar nele).
    /// O contador vai de `a` até antes de `b`, de `passo` em `passo` (None: de
    /// 1 em 1). `conds` traz conferências que quem chama já fez.
    fn confere_rapido(
        &mut self,
        plano: &Plano,
        a: &str,
        b: &str,
        passo: Option<&str>,
        mut conds: Vec<String>,
    ) -> (String, HashMap<String, (String, Option<String>)>) {
        // tem volta, e o contador fica em [0, contador_max]
        for c in [
            format!("icmp slt i64 {}, {}", a, b),
            format!("icmp sge i64 {}, 0", a),
            format!("icmp sle i64 {}, {}", b, plano.contador_max + 1),
        ] {
            let t = self.new_tmp();
            self.emit(&format!("{} = {}", t, c));
            conds.push(t);
        }
        // Último valor do contador e número de voltas. Com passo, o passo
        // fica em [1, 2^31]; enquanto isso não está conferido, as contas usam
        // 1 no lugar dele (só para não dividir por 0: o resultado nem é usado,
        // porque a conferência já deu falso).
        let ult_b = self.new_tmp();
        self.emit(&format!("{} = sub i64 {}, 1", ult_b, b));
        let (ult, voltas) = match passo {
            None => {
                let t = self.new_tmp();
                self.emit(&format!("{} = sub i64 {}, {}", t, b, a));
                (ult_b, t)
            }
            Some(s) => {
                let (c1, c2) = (self.new_tmp(), self.new_tmp());
                self.emit(&format!("{} = icmp sge i64 {}, 1", c1, s));
                self.emit(&format!(
                    "{} = icmp sle i64 {}, {}",
                    c2,
                    s,
                    rapido::CONTADOR_MAX + 1
                ));
                conds.push(c1.clone());
                conds.push(c2);
                let (s1, d, r, ult) = (
                    self.new_tmp(),
                    self.new_tmp(),
                    self.new_tmp(),
                    self.new_tmp(),
                );
                self.emit(&format!("{} = select i1 {}, i64 {}, i64 1", s1, c1, s));
                // último = (b-1) - ((b-1-a) % passo)
                self.emit(&format!("{} = sub i64 {}, {}", d, ult_b, a));
                self.emit(&format!("{} = urem i64 {}, {}", r, d, s1));
                self.emit(&format!("{} = sub i64 {}, {}", ult, ult_b, r));
                // voltas = (b - a + passo - 1) / passo = (b-1-a + passo) / passo
                let (e1, v) = (self.new_tmp(), self.new_tmp());
                self.emit(&format!("{} = add i64 {}, {}", e1, d, s1));
                self.emit(&format!("{} = udiv i64 {}, {}", v, e1, s1));
                (ult, v)
            }
        };
        // cabeçalho de cada lista, lido uma vez: o laço não muda nenhum
        let mut cabecalhos: HashMap<String, (String, String)> = HashMap::new();
        let mut listas = HashMap::new();
        for ac in &plano.acessos {
            let (dados, n) = match cabecalhos.get(&ac.lista) {
                Some(x) => x.clone(),
                None => {
                    let (l, pn, n, dados) = (
                        self.new_tmp(),
                        self.new_tmp(),
                        self.new_tmp(),
                        self.new_tmp(),
                    );
                    let slot = self.vars[&ac.lista].0.clone();
                    self.emit(&format!("{} = load ptr, ptr {}", l, slot));
                    self.emit(&format!(
                        "{} = getelementptr %nyx.list, ptr {}, i32 0, i32 1",
                        pn, l
                    ));
                    self.emit(&format!("{} = load i64, ptr {}{}", n, pn, TB_TAM_LE));
                    self.emit(&format!("{} = load ptr, ptr {}{}", dados, l, TB_DADOS));
                    cabecalhos.insert(ac.lista.clone(), (dados.clone(), n.clone()));
                    (dados, n)
                }
            };
            match &ac.indice {
                Indice::Contador { base, menos } => {
                    let (primeiro, ultimo, base_val) = match base {
                        None => (a.to_string(), ult.clone(), None),
                        Some(e) => {
                            let (bv, bok) = self.expr_seguro(e);
                            conds.push(bok);
                            let f = if *menos { "ssub" } else { "sadd" };
                            let mut ends = Vec::new();
                            for x in [a.to_string(), ult.clone()] {
                                let (r, v, o, no) = (
                                    self.new_tmp(),
                                    self.new_tmp(),
                                    self.new_tmp(),
                                    self.new_tmp(),
                                );
                                self.emit(&format!(
                                    "{} = call {{ i64, i1 }} @llvm.{}.with.overflow.i64(i64 {}, i64 {})",
                                    r, f, x, bv
                                ));
                                self.emit(&format!("{} = extractvalue {{ i64, i1 }} {}, 0", v, r));
                                self.emit(&format!("{} = extractvalue {{ i64, i1 }} {}, 1", o, r));
                                self.emit(&format!("{} = xor i1 {}, true", no, o));
                                conds.push(no);
                                ends.push(v);
                            }
                            (ends[0].clone(), ends[1].clone(), Some(bv))
                        }
                    };
                    // o índice só cresce: basta a primeira e a última volta
                    let (c1, c2) = (self.new_tmp(), self.new_tmp());
                    self.emit(&format!("{} = icmp sge i64 {}, 0", c1, primeiro));
                    self.emit(&format!("{} = icmp slt i64 {}, {}", c2, ultimo, n));
                    conds.push(c1);
                    conds.push(c2);
                    listas.insert(ac.chave.clone(), (dados, base_val));
                }
                Indice::Faixa(_, hi) => {
                    // o menor já é >= 0 (rapido.rs confere)
                    let c = self.new_tmp();
                    self.emit(&format!("{} = icmp slt i64 {}, {}", c, hi, n));
                    conds.push(c);
                    listas.insert(ac.chave.clone(), (dados, None));
                }
            }
        }
        // acumuladores: valor inicial + voltas * (menor/maior soma por volta)
        // cabe no int. Conta em 128 bits, onde nada disso estoura.
        if !plano.acumula.is_empty() {
            let tw = self.new_tmp();
            self.emit(&format!("{} = sext i64 {} to i128", tw, voltas));
            for (nome, lo, hi) in &plano.acumula {
                let slot = self.vars[nome].0.clone();
                let (x0, xw) = (self.new_tmp(), self.new_tmp());
                self.emit(&format!("{} = load i64, ptr {}", x0, slot));
                self.emit(&format!("{} = sext i64 {} to i128", xw, x0));
                for (k, cmp, lim) in [(hi, "sle", i64::MAX), (lo, "sge", i64::MIN)] {
                    let (m, s2, c) = (self.new_tmp(), self.new_tmp(), self.new_tmp());
                    self.emit(&format!("{} = mul i128 {}, {}", m, tw, k));
                    self.emit(&format!("{} = add i128 {}, {}", s2, xw, m));
                    self.emit(&format!("{} = icmp {} i128 {}, {}", c, cmp, s2, lim));
                    conds.push(c);
                }
            }
        }
        let mut ok = conds[0].clone();
        for c in &conds[1..] {
            let t = self.new_tmp();
            self.emit(&format!("{} = and i1 {}, {}", t, ok, c));
            ok = t;
        }
        // Reservas: só quando todo o resto deu certo (antes disso, voltas
        // pode ser um número qualquer). Pedir o espaço não muda nada que o
        // programa veja: a lista só fica com mais capacidade.
        if plano.reservas.is_empty() {
            return (ok, listas);
        }
        let reserva_l = self.new_label("reserva");
        let junta = self.new_label("reserva_fim");
        let pre = self.cur_block.clone();
        self.terminate(&format!(
            "br i1 {}, label %{}, label %{}",
            ok, reserva_l, junta
        ));
        self.start_block(&reserva_l);
        let mut r_ok = "true".to_string();
        for (l, k) in &plano.reservas {
            let (slot, ty) = self.vars[l].clone();
            let size = item_size(ty.elem().unwrap());
            let (lp, extra, r, t) = (
                self.new_tmp(),
                self.new_tmp(),
                self.new_tmp(),
                self.new_tmp(),
            );
            self.emit(&format!("{} = load ptr, ptr {}", lp, slot));
            self.emit(&format!("{} = mul i64 {}, {}", extra, voltas, k));
            self.emit(&format!(
                "{} = call zeroext i1 @nyx_list_reserva(ptr {}, i64 {}, i64 {})",
                r, lp, size, extra
            ));
            self.emit(&format!("{} = and i1 {}, {}", t, r_ok, r));
            r_ok = t;
        }
        let fim_res = self.cur_block.clone();
        self.terminate(&format!("br label %{}", junta));
        self.start_block(&junta);
        let f = self.new_tmp();
        self.emit(&format!(
            "{} = phi i1 [ false, %{} ], [ {}, %{} ]",
            f, pre, r_ok, fim_res
        ));
        (f, listas)
    }

    /// Calcula uma conta de rapido::invariante sem parar o programa se ela
    /// estourar: devolve o valor e um i1 que é falso se estourou.
    fn expr_seguro(&mut self, e: &Expr) -> (String, String) {
        // Conta com uma variável só e números fixos (3 * x + 1): ela cabe
        // nos 64 bits exatamente quando x fica numa faixa que dá para
        // calcular agora. Uma comparação só, em vez de uma por conta.
        if !matches!(e.kind, ExprKind::Int(_) | ExprKind::Var(_))
            && let Some(Afim {
                var: Some(n),
                lo,
                hi,
                ..
            }) = afim(e)
        {
            let (v, _) = self.conta_sem_aviso(e);
            let slot = self.vars[&n].0.clone();
            let (x, d, ok) = (self.new_tmp(), self.new_tmp(), self.new_tmp());
            self.emit(&format!("{} = load i64, ptr {}", x, slot));
            self.emit(&format!("{} = sub i64 {}, {}", d, x, lo));
            self.emit(&format!(
                "{} = icmp ule i64 {}, {}",
                ok,
                d,
                (hi - lo) as u64
            ));
            return (v, ok);
        }
        self.conta_sem_aviso(e)
    }

    /// O mesmo que expr_seguro, conta por conta (o aviso de cada uma junto).
    fn conta_sem_aviso(&mut self, e: &Expr) -> (String, String) {
        match &e.kind {
            ExprKind::Int(k) => (k.to_string(), "true".into()),
            ExprKind::Var(n) => {
                let t = self.new_tmp();
                let slot = self.vars[n].0.clone();
                self.emit(&format!("{} = load i64, ptr {}", t, slot));
                // aviso de estouro de um lado de if que pode não ter sido
                // escolhido: ali a variável vale 0 (veja if_select)
                (t, "true".into())
            }
            ExprKind::Unary(UnOp::Neg, x) => {
                let zero = Expr {
                    id: e.id,
                    kind: ExprKind::Int(0),
                    line: e.line,
                    col: e.col,
                };
                self.conta_segura("ssub", &zero, x)
            }
            ExprKind::Binary(BinOp::Add, l, r) => self.conta_segura("sadd", l, r),
            ExprKind::Binary(BinOp::Sub, l, r) => self.conta_segura("ssub", l, r),
            ExprKind::Binary(BinOp::Mul, l, r) => self.conta_segura("smul", l, r),
            // divisão e resto por um número fixo que não é 0 nem -1: nunca
            // dão erro (veja `conta_sem_parar`)
            ExprKind::Binary(op @ (BinOp::Div | BinOp::Rem), l, r) => {
                let (a, ok) = self.expr_seguro(l);
                let ExprKind::Int(k) = r.kind else {
                    unreachable!("conta_sem_parar só aceita número fixo")
                };
                let t = self.new_tmp();
                // `if x % k == 0: x = x / k`: a divisão é exata (sem resto),
                // e o LLVM troca por um deslocamento só. Se o if não for por
                // esse lado, o valor é descartado pelo select.
                let exata = *op == BinOp::Div
                    && matches!((&l.kind, &self.divisao_exata),
                        (ExprKind::Var(n), Some((m, j))) if n == m && *j == k);
                let f = match (op, exata) {
                    (BinOp::Div, true) => "sdiv exact",
                    (BinOp::Div, false) => "sdiv",
                    _ => "srem",
                };
                self.emit(&format!("{} = {} i64 {}, {}", t, f, a, k));
                (t, ok)
            }
            _ => unreachable!("rapido::invariante só aceita estas contas"),
        }
    }

    fn conta_segura(&mut self, f: &str, l: &Expr, r: &Expr) -> (String, String) {
        let (a, oka) = self.expr_seguro(l);
        let (b, okb) = self.expr_seguro(r);
        let (res, v, o, ok1, ok2) = (
            self.new_tmp(),
            self.new_tmp(),
            self.new_tmp(),
            self.new_tmp(),
            self.new_tmp(),
        );
        self.emit(&format!(
            "{} = call {{ i64, i1 }} @llvm.{}.with.overflow.i64(i64 {}, i64 {})",
            res, f, a, b
        ));
        // Com um número fixo, o resultado sai de uma conta comum (que o
        // LLVM faz com lea, 1 ciclo, em vez de imul, 3 ciclos) e o intrínseco
        // só dá o aviso de estouro, que vira uma comparação.
        if a.parse::<i64>().is_ok() || b.parse::<i64>().is_ok() {
            let op = &f[1..];
            self.emit(&format!("{} = {} i64 {}, {}", v, op, a, b));
        } else {
            self.emit(&format!("{} = extractvalue {{ i64, i1 }} {}, 0", v, res));
        }
        self.emit(&format!("{} = extractvalue {{ i64, i1 }} {}, 1", o, res));
        self.emit(&format!("{} = and i1 {}, {}", ok1, oka, okb));
        self.emit(&format!("{} = select i1 {}, i1 false, i1 {}", ok2, o, ok1));
        (v, ok2)
    }

    /// `if c: x = conta` com `else: x = outra` (ou sem else), em que as
    /// contas são com int e não podem dar outro erro além de estouro: devolve
    /// (x, conta do if, conta do else). Esse if vira um `select`, sem desvio:
    /// o processador calcula as duas contas e fica com uma, em vez de tentar
    /// adivinhar o caminho (e errar metade das vezes, num caso como o de
    /// Collatz). Só a conta escolhida tem o estouro conferido.
    fn if_simples<'b>(
        &self,
        branches: &'b [(Expr, Vec<Stmt>)],
        else_body: &'b Option<Vec<Stmt>>,
    ) -> Option<(String, &'b Expr, Option<&'b Expr>)> {
        let [(_, corpo)] = branches else { return None };
        let atrib = |b: &'b [Stmt]| match b {
            [
                Stmt {
                    kind: StmtKind::Assign { name, value, .. },
                    ..
                },
            ] => Some((name, value)),
            _ => None,
        };
        let (nome, sim) = atrib(corpo)?;
        if self.vars.get(nome).map(|v| &v.1) != Some(&Type::I64) {
            return None;
        }
        // Acumulador do laço rápido: a soma já foi provada antes do laço e
        // sai sem conferência; o LLVM mesmo troca o desvio por select.
        if self
            .rapido
            .as_ref()
            .is_some_and(|r| r.plano.acumulador(nome))
        {
            return None;
        }
        let nao = match else_body {
            None => None,
            Some(b) => {
                let (n2, v2) = atrib(b)?;
                if n2 != nome {
                    return None;
                }
                Some(v2)
            }
        };
        let ok = |e: &Expr| {
            let mut nos = 0;
            conta_sem_parar(e, e.line, &self.vars, &mut nos) && nos <= 8
        };
        if !ok(sim) || !nao.is_none_or(ok) {
            return None;
        }
        Some((nome.clone(), sim, nao))
    }

    fn if_select(&mut self, cond: &Expr, nome: &str, sim: &Expr, nao: Option<&Expr>) {
        let c = self.expr(cond);
        // if x % k == 0 (veja expr_seguro)
        if let ExprKind::Binary(BinOp::Eq, l, r) = &cond.kind
            && let ExprKind::Binary(BinOp::Rem, x, k) = &l.kind
            && let (ExprKind::Var(n), ExprKind::Int(k), ExprKind::Int(0)) =
                (&x.kind, &k.kind, &r.kind)
        {
            self.divisao_exata = Some((n.clone(), *k));
        }
        let (v1, ok1) = self.expr_seguro(sim);
        self.divisao_exata = None;
        let slot = self.vars[nome].0.clone();
        let (v2, ok2, l2) = match nao {
            Some(e) => {
                let (v, ok) = self.expr_seguro(e);
                (v, ok, e.line)
            }
            None => {
                let t = self.new_tmp();
                self.emit(&format!("{} = load i64, ptr {}", t, slot));
                (t, "true".to_string(), sim.line)
            }
        };
        let (v, ok) = (self.new_tmp(), self.new_tmp());
        self.emit(&format!(
            "{} = select i1 {}, i64 {}, i64 {}",
            v, c.op, v1, v2
        ));
        self.emit(&format!(
            "{} = select i1 {}, i1 {}, i1 {}",
            ok, c.op, ok1, ok2
        ));
        if !(ok1 == "true" && ok2 == "true") {
            let (bom, ruim) = (self.new_label("if_ok"), self.new_label("if_estouro"));
            let frio = self.new_label("if_confere");
            // O desvio de toda volta pergunta só "as duas contas cabem?", que
            // quase sempre dá sim e não depende do lado escolhido do if (que
            // o processador erraria metade das vezes, num caso como o de
            // Collatz). Se alguma não cabe, um caminho raro confere se era
            // a escolhida. Em Collatz, isso é uma comparação por volta em vez
            // de quatro instruções juntando "x é ímpar" com "3 * x + 1 cabe".
            let ambos = match (ok1.as_str(), ok2.as_str()) {
                ("true", _) => ok2.clone(),
                (_, "true") => ok1.clone(),
                _ => {
                    let t = self.new_tmp();
                    self.emit(&format!("{} = and i1 {}, {}", t, ok1, ok2));
                    t
                }
            };
            self.terminate(&format!(
                "br i1 {}, label %{}, label %{}, !prof !9103",
                ambos, bom, frio
            ));
            self.start_block(&frio);
            self.terminate(&format!("br i1 {}, label %{}, label %{}", ok, bom, ruim));
            self.start_block(&ruim);
            let linha = self.new_tmp();
            self.emit(&format!(
                "{} = select i1 {}, i64 {}, i64 {}",
                linha, c.op, sim.line, l2
            ));
            self.emit(&format!("call void @nyx_erro_estouro(i64 {})", linha));
            self.terminate("unreachable");
            self.start_block(&bom);
        }
        self.emit(&format!("store i64 {}, ptr {}", v, slot));
    }

    /// Na cópia rápida: o endereço de `lista[indice]`, se esse acesso foi
    /// conferido antes do laço (sem conferir de novo). None se não foi.
    fn slot_rapido(&mut self, lista: &Expr, indice: &Expr, elem: &Type) -> Option<String> {
        let ExprKind::Var(nome) = &lista.kind else {
            return None;
        };
        // laço de dois ponteiros, na cópia conferida antes (ponteiros.rs)
        if let Some(p) = &self.ponteiros
            && let ExprKind::Var(v) = &indice.kind
            && (*v == p.i || *v == p.j)
            && p.listas.contains(nome)
        {
            let (ls, vs) = (self.vars[nome].0.clone(), self.vars[v].0.clone());
            let (l, dados, valor_i, q) = (
                self.new_tmp(),
                self.new_tmp(),
                self.new_tmp(),
                self.new_tmp(),
            );
            self.emit(&format!("{} = load ptr, ptr {}", l, ls));
            self.emit(&format!("{} = load ptr, ptr {}{}", dados, l, TB_DADOS));
            self.emit(&format!("{} = load i64, ptr {}", valor_i, vs));
            self.emit(&format!(
                "{} = getelementptr inbounds {}, ptr {}, i64 {}",
                q,
                llty(elem),
                dados,
                valor_i
            ));
            return Some(q);
        }
        let r = self.rapido.as_ref()?;
        let chave = format!("{}[{}]", nome, rapido::chave(indice));
        let (dados, base) = r.listas.get(&chave)?.clone();
        let ac = r
            .plano
            .acessos
            .iter()
            .find(|a| a.chave == chave)?
            .indice
            .clone();
        let var_slot = self.vars[&r.var].0.clone();
        let idx = match ac {
            Indice::Contador { menos, .. } => {
                let valor_i = self.new_tmp();
                self.emit(&format!("{} = load i64, ptr {}", valor_i, var_slot));
                match base {
                    None => valor_i,
                    Some(bv) => {
                        let t = self.new_tmp();
                        let op = if menos { "sub" } else { "add" };
                        self.emit(&format!("{} = {} nsw i64 {}, {}", t, op, valor_i, bv));
                        t
                    }
                }
            }
            Indice::Faixa(..) => self.expr(indice).op,
        };
        let p = self.new_tmp();
        self.emit(&format!(
            "{} = getelementptr inbounds {}, ptr {}, i64 {}",
            p,
            llty(elem),
            dados,
            idx
        ));
        Some(p)
    }

    /// Na cópia rápida: esta conta com int tem resultado conhecido (veja
    /// rapido::faixa), então não precisa conferir estouro?
    fn sem_conferir(&self, e: &Expr) -> bool {
        if let ExprKind::Binary(BinOp::Add, x, um) = &e.kind
            && let ExprKind::Var(v) = &x.kind
            && matches!(um.kind, ExprKind::Int(1))
            && self.contadores_seguros.contains(v)
        {
            return true;
        }
        if let Some(p) = &self.ponteiros
            && let ExprKind::Binary(op, x, um) = &e.kind
            && let ExprKind::Var(v) = &x.kind
            && matches!(um.kind, ExprKind::Int(1))
            && ((*op == BinOp::Add && *v == p.i) || (*op == BinOp::Sub && *v == p.j))
        {
            // os passos do laço de dois ponteiros (veja ponteiros.rs)
            return true;
        }
        self.rapido
            .as_ref()
            .is_some_and(|r| rapido::faixa(e, &r.var, r.plano.contador_max).is_some())
    }

    /// Valor i1: o valor do match combina com este padrão?
    fn pattern_test(
        &mut self,
        v: &Val,
        tag: Option<&str>,
        en: Option<&EnumDef>,
        pat: &Pattern,
    ) -> String {
        let t = self.new_tmp();
        match pat {
            Pattern::Int(n) => self.emit(&format!("{} = icmp eq i64 {}, {}", t, v.op, n)),
            Pattern::Bool(b) => self.emit(&format!("{} = icmp eq i1 {}, {}", t, v.op, b)),
            Pattern::Str(s) => {
                let k = self.texto_fixo(s);
                self.emit(&format!(
                    "{} = call i1 @nyx_str_eq(%nyx.str {}, %nyx.str {})",
                    t, v.op, k
                ));
            }
            Pattern::Variant { variant, .. } => {
                let k = en
                    .unwrap()
                    .variants
                    .iter()
                    .position(|x| x.0 == *variant)
                    .unwrap();
                self.emit(&format!("{} = icmp eq i64 {}, {}", t, tag.unwrap(), k));
            }
            Pattern::Any => unreachable!("tratado em match_stmt"),
        }
        t
    }

    /// Posição e tipo do campo `field` da struct `name`.
    fn field_info(&self, name: &str, field: &str) -> (usize, Type) {
        let def = self
            .checked
            .structs
            .iter()
            .find(|s| s.name == name)
            .unwrap();
        let k = def.fields.iter().position(|(f, _)| f == field).unwrap();
        (k, def.fields[k].1.clone())
    }

    /// Endereço do campo `field` dentro da struct `s`.
    fn field_slot(&mut self, s: &Val, field: &str) -> String {
        let Type::Named(name) = &s.ty else {
            unreachable!("o verificador garante que é uma struct")
        };
        let (k, _) = self.field_info(name, field);
        let p = self.new_tmp();
        self.emit(&format!(
            "{} = getelementptr {}, ptr {}, i32 0, i32 {}",
            p,
            struct_ty(name),
            s.op,
            k
        ));
        p
    }

    /// Ponto(1, 2): pede memória do tamanho da struct e guarda cada campo.
    fn construct(&mut self, name: &str, args: &[Expr], ty: Type) -> Val {
        let vals: Vec<Val> = args.iter().map(|a| self.expr(a)).collect();
        // Tamanho da struct: o endereço do "item 1" de uma lista que começa
        // no endereço 0. O LLVM troca isso pelo número na compilação.
        let st = struct_ty(name);
        let fim = self.new_tmp();
        let tam = self.new_tmp();
        let p = self.new_tmp();
        self.emit(&format!("{} = getelementptr {}, ptr null, i32 1", fim, st));
        self.emit(&format!("{} = ptrtoint ptr {} to i64", tam, fim));
        self.emit(&format!("{} = call ptr @nyx_aloca(i64 {})", p, tam));
        for (k, v) in vals.iter().enumerate() {
            let f = self.new_tmp();
            self.emit(&format!(
                "{} = getelementptr {}, ptr {}, i32 0, i32 {}",
                f, st, p, k
            ));
            self.emit(&format!(
                "store {} {}, ptr {}{}",
                llty(&v.ty),
                v.op,
                f,
                TB_CAMPO
            ));
        }
        Val { op: p, ty }
    }

    /// ponto.x = valor e ponto.x op= valor, na mesma ordem do Python que
    /// `index_assign`.
    fn field_assign(
        &mut self,
        target: &Expr,
        field: &str,
        op: Option<BinOp>,
        value: &Expr,
        line: usize,
    ) {
        let v = match op {
            None => self.expr(value),
            Some(_) => Val {
                op: String::new(),
                ty: Type::Unit,
            },
        };
        let s = self.expr(target);
        let slot = self.field_slot(&s, field);
        let Type::Named(name) = &s.ty else {
            unreachable!()
        };
        let (_, ft) = self.field_info(name, field);
        let lt = llty(&ft);
        let new = match op {
            None => v,
            Some(op) => {
                let old = self.new_tmp();
                self.emit(&format!("{} = load {}, ptr {}{}", old, lt, slot, TB_CAMPO));
                let old = Val {
                    op: old,
                    ty: ft.clone(),
                };
                let v = self.expr(value);
                self.binary_vals(op, old, v, ft.clone(), line)
            }
        };
        self.emit(&format!(
            "store {} {}, ptr {}{}",
            lt, new.op, slot, TB_CAMPO
        ));
    }

    /// Endereço de `lista[indice]`: sem conferir, se a cópia rápida do laço
    /// já conferiu esse acesso; senão, calculando e conferindo.
    fn slot_lista(&mut self, lista: &Expr, indice: &Expr, elem: &Type, line: usize) -> String {
        if let Some(p) = self.slot_rapido(lista, indice, elem) {
            return p;
        }
        let l = self.expr(lista);
        let i = self.indice(indice);
        self.list_slot(&l.op, &i, elem, line)
    }

    /// Um índice de lista ou de texto. Vale de 0 a n-1; só um número fixo
    /// negativo escrito no código (como `l[-1]`) conta do fim. Um índice
    /// calculado que dá negativo é erro: quase sempre é um `i - 1` que passou
    /// do começo, e contar do fim esconderia o bug.
    fn indice(&mut self, e: &Expr) -> Posicao {
        let fixo = match &e.kind {
            ExprKind::Int(k) if *k < 0 => Some(*k),
            ExprKind::Unary(UnOp::Neg, x) => match x.kind {
                ExprKind::Int(k) if k > 0 => Some(-k),
                _ => None,
            },
            _ => None,
        };
        match fixo {
            Some(k) => Posicao {
                op: k.to_string(),
                fim: "_fim",
            },
            None => Posicao {
                op: self.expr(e).op,
                fim: "",
            },
        }
    }

    /// Endereço do item `i` da lista `l`, cujos itens são do tipo `elem`.
    fn list_slot(&mut self, l: &str, i: &Posicao, elem: &Type, line: usize) -> String {
        let t = self.new_tmp();
        self.emit(&format!(
            "{} = call ptr @nyx_list_slot{}(ptr {}, i64 {}, i64 {}, i64 {})",
            t,
            i.fim,
            l,
            i.op,
            item_size(elem),
            line
        ));
        t
    }

    /// [a, b, c]: calcula os itens, cria a lista com esse tamanho e guarda
    /// cada item na sua posição.
    fn list_literal(&mut self, items: &[Expr], ty: Type) -> Val {
        let elem = ty.elem().unwrap().clone();
        let vals: Vec<Val> = items.iter().map(|x| self.expr(x)).collect();
        let l = self.new_tmp();
        self.emit(&format!(
            "{} = call ptr @nyx_list_new(i64 {}, i64 {})",
            l,
            item_size(&elem),
            vals.len()
        ));
        if !vals.is_empty() {
            let dados = self.new_tmp();
            self.emit(&format!("{} = load ptr, ptr {}{}", dados, l, TB_DADOS));
            for (k, v) in vals.iter().enumerate() {
                let p = self.new_tmp();
                let lt = llty(&elem);
                self.emit(&format!(
                    "{} = getelementptr {}, ptr {}, i64 {}",
                    p, lt, dados, k
                ));
                self.guarda_item(lt, &v.op, &p);
            }
        }
        Val { op: l, ty }
    }

    /// lista.append(x) e lista.pop()
    fn method(&mut self, obj: &Expr, name: &str, args: &[Expr], ty: Type, line: usize) -> Val {
        let l = self.expr(obj);
        if matches!(l.ty, Type::Dict(..)) {
            return self.dict_method(&l, name, args, ty);
        }
        let elem = l.ty.elem().unwrap().clone();
        let lt = llty(&elem);
        let size = item_size(&elem);
        let slot = self.new_tmp();
        if name == "append" {
            let v = self.expr(&args[0]);
            // Na cópia rápida, com espaço reservado antes do laço: só grava.
            if let ExprKind::Var(nome) = &obj.kind
                && self
                    .rapido
                    .as_ref()
                    .is_some_and(|r| r.plano.reservas.iter().any(|(l, _)| l == nome))
            {
                let (pn, n, n1, dados) = (
                    self.new_tmp(),
                    self.new_tmp(),
                    self.new_tmp(),
                    self.new_tmp(),
                );
                self.emit(&format!(
                    "{} = getelementptr %nyx.list, ptr {}, i32 0, i32 1",
                    pn, l.op
                ));
                self.emit(&format!("{} = load i64, ptr {}{}", n, pn, TB_TAM_LE));
                self.emit(&format!("{} = add nsw i64 {}, 1", n1, n));
                self.emit(&format!("store i64 {}, ptr {}{}", n1, pn, TB_TAM));
                self.emit(&format!("{} = load ptr, ptr {}{}", dados, l.op, TB_DADOS));
                self.emit(&format!(
                    "{} = getelementptr inbounds {}, ptr {}, i64 {}",
                    slot, lt, dados, n
                ));
                self.guarda_item(lt, &v.op, &slot);
                return Val {
                    op: String::new(),
                    ty,
                };
            }
            self.emit(&format!(
                "{} = call ptr @nyx_list_push(ptr {}, i64 {})",
                slot, l.op, size
            ));
            self.guarda_item(lt, &v.op, &slot);
            return Val {
                op: String::new(),
                ty,
            };
        }
        // pop
        self.emit(&format!(
            "{} = call ptr @nyx_list_pop(ptr {}, i64 {}, i64 {})",
            slot, l.op, size, line
        ));
        let t = self.new_tmp();
        self.carrega_item(&t, lt, &slot);
        Val { op: t, ty }
    }

    /// lista[i] = valor e lista[i] op= valor, na ordem do Python: em `l[i] = v`,
    /// primeiro v; em `l[i] += v`, primeiro l[i] e depois v.
    fn index_assign(
        &mut self,
        target: &Expr,
        index: &Expr,
        op: Option<BinOp>,
        value: &Expr,
        line: usize,
    ) {
        if let Type::Dict(_, vt) = self.ty_of(target) {
            return self.dict_assign(target, index, op, value, &vt, line);
        }
        let elem = self.ty_of(target).elem().unwrap().clone();
        let lt = llty(&elem);
        let new = match op {
            None => {
                let v = self.expr(value);
                let slot = self.slot_lista(target, index, &elem, line);
                self.guarda_item(lt, &v.op, &slot);
                return;
            }
            Some(op) => {
                if let Some(slot) = self.slot_rapido(target, index, &elem) {
                    let old = self.new_tmp();
                    self.carrega_item(&old, lt, &slot);
                    let old = Val {
                        op: old,
                        ty: elem.clone(),
                    };
                    let v = self.expr(value);
                    let new = self.binary_vals(op, old, v, elem.clone(), line);
                    self.guarda_item(lt, &new.op, &slot);
                    return;
                }
                let l = self.expr(target);
                let i = self.indice(index);
                let slot = self.list_slot(&l.op, &i, &elem, line);
                let old = self.new_tmp();
                self.carrega_item(&old, lt, &slot);
                let old = Val {
                    op: old,
                    ty: elem.clone(),
                };
                let v = self.expr(value);
                let new = self.binary_vals(op, old, v, elem.clone(), line);
                // Endereço calculado de novo: o valor pode ter chamado uma
                // função que fez a lista crescer (e mudar de lugar na memória).
                // Sem chamadas no meio, o LLVM percebe que é o mesmo e reaproveita.
                (self.list_slot(&l.op, &i, &elem, line), new)
            }
        };
        self.guarda_item(lt, &new.1.op, &new.0);
    }

    /// Chama a função `nyx_dict_{f}_int` ou `_str` do runtime (f é put, find
    /// ou get) e devolve o endereço do valor que ela achou.
    fn dict_call(&mut self, f: &str, d: &str, key: &Val, line: Option<usize>) -> String {
        let line = line.map(|l| format!(", i64 {}", l)).unwrap_or_default();
        let key = if key.ty == Type::Str {
            // os dois campos crus do texto: o runtime guarda a chave
            let (a, b) = (self.new_tmp(), self.new_tmp());
            self.emit(&format!("{} = extractvalue %nyx.str {}, 0", a, key.op));
            self.emit(&format!("{} = extractvalue %nyx.str {}, 1", b, key.op));
            // primeiro o caminho curto, no próprio programa; se ele não
            // achar, o runtime
            let (r, nulo) = (self.new_tmp(), self.new_tmp());
            self.emit(&format!(
                "{} = call ptr @nyx_dict_texto_acha(ptr {}, ptr {}, i64 {})",
                r, d, a, b
            ));
            self.emit(&format!("{} = icmp eq ptr {}, null", nulo, r));
            let antes = self.cur_block.clone();
            let lento = self.new_label("dict_runtime");
            let fim = self.new_label("dict_achou");
            self.terminate(&format!("br i1 {}, label %{}, label %{}", nulo, lento, fim));
            self.start_block(&lento);
            let t = self.new_tmp();
            self.emit(&format!(
                "{} = call ptr @nyx_dict_{}_str(ptr {}, ptr {}, i64 {}{})",
                t, f, d, a, b, line
            ));
            let depois = self.cur_block.clone();
            self.terminate(&format!("br label %{}", fim));
            self.start_block(&fim);
            let v = self.new_tmp();
            self.emit(&format!(
                "{} = phi ptr [ {}, %{} ], [ {}, %{} ]",
                v, r, antes, t, depois
            ));
            return v;
        } else {
            format!("_int(ptr {}, i64 {}{})", d, key.op, line)
        };
        let t = self.new_tmp();
        self.emit(&format!("{} = call ptr @nyx_dict_{}{}", t, f, key));
        t
    }

    /// d[k] = v e d[k] op= v. Como nas listas, o endereço é procurado de
    /// novo depois de calcular v (que pode ter feito o dicionário crescer).
    fn dict_assign(
        &mut self,
        target: &Expr,
        index: &Expr,
        op: Option<BinOp>,
        value: &Expr,
        vt: &Type,
        line: usize,
    ) {
        let lt = llty(vt);
        // d[k] = d.get(k, x) + e: uma busca só (veja dict_poe)
        if op.is_none()
            && let ExprKind::Var(dn) = &target.kind
            && let ExprKind::Binary(bop @ (BinOp::Add | BinOp::Sub | BinOp::Mul), l, r) =
                &value.kind
            && let ExprKind::Method(obj, m, args) = &l.kind
            && m == "get"
            && args.len() == 2
            && matches!(&obj.kind, ExprKind::Var(n) if n == dn)
            && rapido::chave(&args[0]) == rapido::chave(index)
            && self.sem_efeito(index, dn)
            && self.sem_efeito(r, dn)
            && valor_simples(&args[1], dn)
        {
            let d = self.expr(target);
            let k = self.expr(index);
            let (slot, novo) = self.dict_poe(&d.op, &k);
            let x = self.expr(&args[1]);
            let (atual, old) = (self.new_tmp(), self.new_tmp());
            self.emit(&format!("{} = load {}, ptr {}", atual, lt, slot));
            self.emit(&format!(
                "{} = select i1 {}, {} {}, {} {}",
                old, novo, lt, x.op, lt, atual
            ));
            let old = Val {
                op: old,
                ty: vt.clone(),
            };
            let v = self.expr(r);
            let new = self.binary_vals(*bop, old, v, vt.clone(), line);
            self.emit(&format!("store {} {}, ptr {}", lt, new.op, slot));
            return;
        }
        let (d, k, new) = match op {
            None => {
                let v = self.expr(value);
                let d = self.expr(target);
                let k = self.expr(index);
                (d, k, v)
            }
            Some(op) => {
                let d = self.expr(target);
                let k = self.expr(index);
                let slot = self.dict_call("get", &d.op, &k, Some(line));
                let old = self.new_tmp();
                self.emit(&format!("{} = load {}, ptr {}", old, lt, slot));
                let old = Val {
                    op: old,
                    ty: vt.clone(),
                };
                let v = self.expr(value);
                let new = self.binary_vals(op, old, v, vt.clone(), line);
                (d, k, new)
            }
        };
        let slot = self.dict_call("put", &d.op, &k, None);
        self.emit(&format!("store {} {}, ptr {}", lt, new.op, slot));
    }

    /// Põe a chave k no dicionário d (com valor zerado, se ela não existia) e
    /// devolve o endereço do valor e um i1 que diz se a chave é nova. Nova é
    /// quando o tamanho (primeiro campo do dicionário) mudou.
    fn dict_poe(&mut self, d: &str, k: &Val) -> (String, String) {
        let (n0, n1, novo) = (self.new_tmp(), self.new_tmp(), self.new_tmp());
        self.emit(&format!("{} = load i64, ptr {}", n0, d));
        let slot = self.dict_call("put", d, k, None);
        self.emit(&format!("{} = load i64, ptr {}", n1, d));
        self.emit(&format!("{} = icmp ne i64 {}, {}", novo, n0, n1));
        (slot, novo)
    }

    /// A conta pode ser feita antes ou depois de pôr uma chave nova no
    /// dicionário `dn` sem mudar nada que o programa veja? Sem chamadas (que
    /// podem fazer qualquer coisa), sem citar `dn` e sem ler dicionário
    /// nenhum (outra variável pode ser o mesmo dicionário). Se a conta parar
    /// o programa com erro, pára do mesmo jeito: a chave posta a mais não
    /// aparece em lugar nenhum.
    fn sem_efeito(&self, e: &Expr, dn: &str) -> bool {
        match &e.kind {
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_) | ExprKind::Str(_) => true,
            ExprKind::Var(n) => n != dn,
            ExprKind::Unary(_, x) | ExprKind::Field(x, _) => self.sem_efeito(x, dn),
            ExprKind::Binary(op, l, r) => {
                !matches!(op, BinOp::In | BinOp::NotIn)
                    && self.sem_efeito(l, dn)
                    && self.sem_efeito(r, dn)
            }
            ExprKind::Index(b, i) => {
                !matches!(self.ty_of(b), Type::Dict(..))
                    && self.sem_efeito(b, dn)
                    && self.sem_efeito(i, dn)
            }
            _ => false,
        }
    }

    /// `if k in d: d[k] op= v1` com `else: d[k] = v2` (ou o contrário, com
    /// `not in`): o jeito de contar. Devolve as partes, se for esse o caso e
    /// as contas puderem ir para depois de pôr a chave (sem_efeito).
    fn contagem<'b>(
        &self,
        branches: &'b [(Expr, Vec<Stmt>)],
        else_body: &'b Option<Vec<Stmt>>,
    ) -> Option<Contagem<'b>> {
        let [(cond, corpo)] = branches else {
            return None;
        };
        let senao = else_body.as_ref()?;
        let ExprKind::Binary(op @ (BinOp::In | BinOp::NotIn), k, dv) = &cond.kind else {
            return None;
        };
        let ExprKind::Var(dn) = &dv.kind else {
            return None;
        };
        if !matches!(self.vars.get(dn).map(|v| &v.1), Some(Type::Dict(..))) {
            return None;
        }
        let (existe, nova) = if *op == BinOp::In {
            (corpo, senao)
        } else {
            (senao, corpo)
        };
        let atrib = |b: &'b [Stmt]| match b {
            [
                Stmt {
                    kind:
                        StmtKind::IndexAssign {
                            target,
                            index,
                            op,
                            value,
                        },
                    line,
                    ..
                },
            ] if matches!(&target.kind, ExprKind::Var(n) if n == dn)
                && rapido::chave(index) == rapido::chave(k) =>
            {
                Some((*op, value, *line))
            }
            _ => None,
        };
        let (Some(op1), v1, linha1) = atrib(existe)? else {
            return None;
        };
        let (None, v2, _) = atrib(nova)? else {
            return None;
        };
        if !self.sem_efeito(k, dn) || !self.sem_efeito(v1, dn) || !self.sem_efeito(v2, dn) {
            return None;
        }
        Some(Contagem {
            dict: dv,
            chave: k,
            op: op1,
            soma: v1,
            linha_soma: linha1,
            inicio: v2,
        })
    }

    /// Gera a contagem com uma busca só: põe a chave (dict_poe) e, se ela é
    /// nova, guarda o valor inicial; se não, faz a conta no valor que já tinha.
    fn gera_contagem(&mut self, c: Contagem) {
        let Type::Dict(_, vt) = self.ty_of(c.dict) else {
            unreachable!("contagem só aceita dicionário")
        };
        let lt = llty(&vt);
        let d = self.expr(c.dict);
        let k = self.expr(c.chave);
        let (slot, novo) = self.dict_poe(&d.op, &k);
        let (nova_l, existe_l, fim) = (
            self.new_label("chave_nova"),
            self.new_label("chave_existe"),
            self.new_label("fim_contagem"),
        );
        self.terminate(&format!(
            "br i1 {}, label %{}, label %{}",
            novo, nova_l, existe_l
        ));
        self.start_block(&nova_l);
        let v = self.expr(c.inicio);
        self.emit(&format!("store {} {}, ptr {}", lt, v.op, slot));
        self.branch_to(&fim);
        self.start_block(&existe_l);
        let old = self.new_tmp();
        self.emit(&format!("{} = load {}, ptr {}", old, lt, slot));
        let old = Val {
            op: old,
            ty: (*vt).clone(),
        };
        let v = self.expr(c.soma);
        let new = self.binary_vals(c.op, old, v, (*vt).clone(), c.linha_soma);
        self.emit(&format!("store {} {}, ptr {}", lt, new.op, slot));
        self.branch_to(&fim);
        self.start_block(&fim);
    }

    /// d.get(k, padrão), d.keys(), d.values()
    fn dict_method(&mut self, d: &Val, name: &str, args: &[Expr], ty: Type) -> Val {
        let t = self.new_tmp();
        match name {
            "keys" | "values" => {
                self.emit(&format!(
                    "{} = call ptr @nyx_dict_{}(ptr {})",
                    t, name, d.op
                ));
                Val { op: t, ty }
            }
            _ => {
                // get: procura; se não achou, fica com o padrão
                let k = self.expr(&args[0]);
                let padrao = self.expr(&args[1]);
                let slot = self.dict_call("find", &d.op, &k, None);
                let lt = llty(&ty);
                let vazio = self.new_tmp();
                self.emit(&format!("{} = icmp eq ptr {}, null", vazio, slot));
                let antes = self.cur_block.clone();
                let tem = self.new_label("get_tem");
                let fim = self.new_label("get_fim");
                self.terminate(&format!("br i1 {}, label %{}, label %{}", vazio, fim, tem));
                self.start_block(&tem);
                let x = self.new_tmp();
                self.emit(&format!("{} = load {}, ptr {}", x, lt, slot));
                self.terminate(&format!("br label %{}", fim));
                self.start_block(&fim);
                self.emit(&format!(
                    "{} = phi {} [ {}, %{} ], [ {}, %{} ]",
                    t, lt, padrao.op, antes, x, tem
                ));
                Val { op: t, ty }
            }
        }
    }

    /// `x in coleção`: valor i1.
    fn contains(&mut self, x: &Val, c: &Val) -> String {
        let t = self.new_tmp();
        match &c.ty {
            Type::Dict(..) => {
                let slot = self.dict_call("find", &c.op, x, None);
                self.emit(&format!("{} = icmp ne ptr {}, null", t, slot));
            }
            Type::Str => {
                self.emit(&format!(
                    "{} = call i1 @nyx_texto_contem(%nyx.str {}, %nyx.str {})",
                    t, c.op, x.op
                ));
            }
            _ => {
                // lista: compara item por item até achar
                let elem = c.ty.elem().unwrap().clone();
                let lt = llty(&elem);
                let (pn, n, dados) = (self.new_tmp(), self.new_tmp(), self.new_tmp());
                self.emit(&format!(
                    "{} = getelementptr %nyx.list, ptr {}, i32 0, i32 1",
                    pn, c.op
                ));
                self.emit(&format!("{} = load i64, ptr {}{}", n, pn, TB_TAM_LE));
                self.emit(&format!("{} = load ptr, ptr {}{}", dados, c.op, TB_DADOS));
                let antes = self.cur_block.clone();
                let laco = self.new_label("in_laco");
                let corpo = self.new_label("in_corpo");
                let prox = self.new_label("in_prox");
                let fim = self.new_label("in_fim");
                let (i, i2) = (self.new_tmp(), self.new_tmp());
                self.terminate(&format!("br label %{}", laco));
                self.start_block(&laco);
                self.emit(&format!(
                    "{} = phi i64 [ 0, %{} ], [ {}, %{} ]",
                    i, antes, i2, prox
                ));
                let acabou = self.new_tmp();
                self.emit(&format!("{} = icmp sge i64 {}, {}", acabou, i, n));
                self.terminate(&format!(
                    "br i1 {}, label %{}, label %{}",
                    acabou, fim, corpo
                ));
                self.start_block(&corpo);
                let (p, item) = (self.new_tmp(), self.new_tmp());
                self.emit(&format!(
                    "{} = getelementptr {}, ptr {}, i64 {}",
                    p, lt, dados, i
                ));
                self.carrega_item(&item, lt, &p);
                let item = Val { op: item, ty: elem };
                let igual = self.binary_vals(BinOp::Eq, item, x.clone(), Type::Bool, 0);
                let corpo_fim = self.cur_block.clone();
                self.terminate(&format!(
                    "br i1 {}, label %{}, label %{}",
                    igual.op, fim, prox
                ));
                self.start_block(&prox);
                self.emit(&format!("{} = add i64 {}, 1", i2, i));
                self.terminate(&format!("br label %{}", laco));
                self.start_block(&fim);
                self.emit(&format!(
                    "{} = phi i1 [ false, %{} ], [ true, %{} ]",
                    t, laco, corpo_fim
                ));
            }
        }
        t
    }

    /// Imprime um valor sem pular linha. Textos dentro de listas aparecem
    /// entre aspas (`repr`), como no Python: print(["a"]) mostra ['a'].
    fn print_value(&mut self, v: &Val, repr: bool) {
        match &v.ty {
            Type::Str => {
                let f = if repr {
                    "nyx_print_repr_texto"
                } else {
                    "nyx_print_texto"
                };
                self.emit(&format!("call void @{}(%nyx.str {})", f, v.op));
            }
            Type::List(_) | Type::Named(_) | Type::Dict(..) => {
                let f = self.printer(&v.ty);
                self.emit(&format!("call void {}(ptr {})", f, v.op));
            }
            Type::I64 => self.emit(&format!("call void @nyx_print_i64(i64 {})", v.op)),
            Type::F64 => self.emit(&format!("call void @nyx_print_f64(double {})", v.op)),
            _ => self.emit(&format!("call void @nyx_print_bool(i1 zeroext {})", v.op)),
        }
    }

    /// Função que imprime uma lista ou struct do tipo `t`, gerada na primeira
    /// vez que esse tipo é impresso. Uma lista de listas chama a função do tipo
    /// de dentro; uma struct chama a de cada campo.
    fn printer(&mut self, t: &Type) -> String {
        let symbol = printer_symbol(t);
        if !self.printers.insert(t.clone()) {
            return symbol;
        }
        // Guarda o estado da função que está sendo gerada agora, monta esta
        // num `out` vazio e depois devolve tudo como estava.
        let saved = (
            std::mem::take(&mut self.out),
            self.tmp,
            self.cur_block.clone(),
            self.terminated,
        );
        self.tmp = 0;
        let _ = writeln!(self.out, "define internal void {}(ptr %l) {{", symbol);
        self.start_block("entry");
        match t {
            Type::Named(name) if self.enum_def(name).is_some() => self.enum_printer_body(name),
            Type::Named(name) => self.struct_printer_body(name),
            Type::Dict(k, v) => self.dict_printer_body(k, v),
            _ => self.list_printer_body(t),
        }
        self.out.push_str("}\n\n");
        let code = std::mem::replace(&mut self.out, saved.0);
        self.printer_code.push_str(&code);
        self.tmp = saved.1;
        self.cur_block = saved.2;
        self.terminated = saved.3;
        symbol
    }

    /// Ponto(x=1, y=2), como as dataclasses do Python.
    fn struct_printer_body(&mut self, name: &str) {
        let def = self
            .checked
            .structs
            .iter()
            .find(|s| s.name == name)
            .unwrap()
            .clone();
        for (k, (field, ft)) in def.fields.iter().enumerate() {
            let before = if k == 0 {
                format!("{}(", name)
            } else {
                ", ".to_string()
            };
            self.print_literal(&format!("{}{}=", before, field));
            let p = self.new_tmp();
            let v = self.new_tmp();
            self.emit(&format!(
                "{} = getelementptr {}, ptr %l, i32 0, i32 {}",
                p,
                struct_ty(name),
                k
            ));
            self.emit(&format!("{} = load {}, ptr {}", v, llty(ft), p));
            let v = Val {
                op: v,
                ty: ft.clone(),
            };
            self.print_value(&v, true);
        }
        if def.fields.is_empty() {
            self.print_literal(&format!("{}(", name));
        }
        self.print_literal(")");
        self.terminate("ret void");
    }

    /// Token.Mais, ou Token.Numero(valor=3): olha a etiqueta e imprime a
    /// variante certa.
    fn enum_printer_body(&mut self, name: &str) {
        let en = self.enum_def(name).unwrap();
        self.emit("%tag = load i64, ptr %l");
        for (k, (v, fields)) in en.variants.iter().enumerate() {
            let yes = format!("v{}", k);
            let no = format!("n{}", k);
            let c = self.new_tmp();
            self.emit(&format!("{} = icmp eq i64 %tag, {}", c, k));
            self.terminate(&format!("br i1 {}, label %{}, label %{}", c, yes, no));
            self.start_block(&yes);
            if fields.is_empty() {
                self.print_literal(&format!("{}.{}", name, v));
            }
            for (i, (field, ft)) in fields.iter().enumerate() {
                let before = if i == 0 {
                    format!("{}.{}(", name, v)
                } else {
                    ", ".to_string()
                };
                self.print_literal(&format!("{}{}=", before, field));
                let p = self.new_tmp();
                let x = self.new_tmp();
                self.emit(&format!(
                    "{} = getelementptr {}, ptr %l, i32 0, i32 {}",
                    p,
                    variant_ty(name, v),
                    i + 1
                ));
                self.emit(&format!("{} = load {}, ptr {}", x, llty(ft), p));
                let x = Val {
                    op: x,
                    ty: ft.clone(),
                };
                self.print_value(&x, true);
            }
            if !fields.is_empty() {
                self.print_literal(")");
            }
            self.terminate("ret void");
            self.start_block(&no);
        }
        self.terminate("ret void");
    }

    /// {'a': 1, 'b': 2}: percorre as entradas em ordem de inserção.
    fn dict_printer_body(&mut self, k: &Type, v: &Type) {
        self.emit("call void @nyx_print_abre_chave()");
        self.emit("%n = load i64, ptr %l");
        self.terminate("br label %laco");
        self.start_block("laco");
        self.emit("%i = phi i64 [ 0, %entry ], [ %i2, %proximo ]");
        self.emit("%acabou = icmp sge i64 %i, %n");
        self.terminate("br i1 %acabou, label %fim, label %corpo");
        self.start_block("corpo");
        self.emit("%primeiro = icmp eq i64 %i, 0");
        self.terminate("br i1 %primeiro, label %item, label %virgula");
        self.start_block("virgula");
        self.emit("call void @nyx_print_virgula()");
        self.terminate("br label %item");
        self.start_block("item");
        for (f, t) in [("key", k), ("value", v)] {
            let p = self.new_tmp();
            let x = self.new_tmp();
            self.emit(&format!(
                "{} = call ptr @nyx_dict_{}_at(ptr %l, i64 %i)",
                p, f
            ));
            self.emit(&format!("{} = load {}, ptr {}", x, llty(t), p));
            self.print_value(
                &Val {
                    op: x,
                    ty: t.clone(),
                },
                true,
            );
            if f == "key" {
                self.emit("call void @nyx_print_dois_pontos()");
            }
        }
        self.terminate("br label %proximo");
        self.start_block("proximo");
        self.emit("%i2 = add i64 %i, 1");
        self.terminate("br label %laco");
        self.start_block("fim");
        self.emit("call void @nyx_print_fecha_chave()");
        self.terminate("ret void");
    }

    /// Mostra um texto fixo, guardado junto com os textos do programa.
    fn print_literal(&mut self, text: &str) {
        self.strings.push(text.to_string());
        self.emit(&format!(
            "call void @nyx_print_str(ptr @.str.{}, i64 {})",
            self.strings.len() - 1,
            text.len()
        ));
    }

    /// [1, 2, 3]: percorre os itens com vírgula entre eles.
    fn list_printer_body(&mut self, t: &Type) {
        let elem = t.elem().unwrap().clone();
        let lt = llty(&elem);
        self.emit("call void @nyx_print_abre()");
        self.emit("%pn = getelementptr %nyx.list, ptr %l, i32 0, i32 1");
        self.emit(&format!("%n = load i64, ptr %pn{}", TB_TAM_LE));
        self.emit(&format!("%dados = load ptr, ptr %l{}", TB_DADOS));
        self.terminate("br label %laco");
        self.start_block("laco");
        self.emit("%i = phi i64 [ 0, %entry ], [ %i2, %proximo ]");
        self.emit("%acabou = icmp sge i64 %i, %n");
        self.terminate("br i1 %acabou, label %fim, label %corpo");
        self.start_block("corpo");
        self.emit("%primeiro = icmp eq i64 %i, 0");
        self.terminate("br i1 %primeiro, label %item, label %virgula");
        self.start_block("virgula");
        self.emit("call void @nyx_print_virgula()");
        self.terminate("br label %item");
        self.start_block("item");
        self.emit(&format!("%p = getelementptr {}, ptr %dados, i64 %i", lt));
        self.carrega_item("%v", lt, "%p");
        let v = Val {
            op: "%v".into(),
            ty: elem,
        };
        self.print_value(&v, true);
        self.terminate("br label %proximo");
        self.start_block("proximo");
        self.emit("%i2 = add i64 %i, 1");
        self.terminate("br label %laco");
        self.start_block("fim");
        self.emit("call void @nyx_print_fecha()");
        self.terminate("ret void");
    }

    fn binary(&mut self, op: BinOp, l: &Expr, r: &Expr, ty: Type, line: usize) -> Val {
        use BinOp::*;
        if matches!(op, And | Or) {
            return self.short_circuit(op, l, r);
        }
        if ty == Type::F64
            && matches!(op, Add | Sub)
            && let Some(v) = self.fmuladd(op, l, r)
        {
            return v;
        }
        let a = self.expr(l);
        let b = self.expr(r);
        self.binary_vals(op, a, b, ty, line)
    }

    /// `x * y + c`, `c + x * y`, `x * y - c` e `c - x * y` com float viram
    /// @llvm.fmuladd, que o LLVM faz numa instrução só (FMA) quando o
    /// processador tem: como o clang faz com o C. Juntar aqui, e não só com
    /// a marca `contract`, importa quando o produto aparece duas vezes
    /// (`zr * zr + zi * zi` e `zr * zr - zi * zi`, em bench/mandel): o
    /// LLVM calcularia o produto uma vez só e não juntaria mais nada. As
    /// partes são calculadas na ordem em que estão escritas.
    fn fmuladd<'e>(&mut self, op: BinOp, l: &'e Expr, r: &'e Expr) -> Option<Val> {
        fn produto<'e>(g: &Gen, e: &'e Expr) -> Option<(&'e Expr, &'e Expr)> {
            match &e.kind {
                ExprKind::Binary(BinOp::Mul, x, y)
                    if g.ty_of(x) == Type::F64 && g.ty_of(y) == Type::F64 =>
                {
                    Some((x, y))
                }
                _ => None,
            }
        }
        let (x, y, c, c_primeiro) = if let Some((x, y)) = produto(self, l) {
            (x, y, r, false)
        } else if let Some((x, y)) = produto(self, r) {
            (x, y, l, true)
        } else {
            return None;
        };
        if self.ty_of(c) != Type::F64 {
            return None;
        }
        let cv = if c_primeiro {
            Some(self.expr(c).op)
        } else {
            None
        };
        let mut xv = self.expr(x).op;
        let yv = self.expr(y).op;
        let mut cv = match cv {
            Some(v) => v,
            None => self.expr(c).op,
        };
        // trocar o sinal é exato: x*y - c = x*y + (-c); c - x*y = (-x)*y + c
        if op == BinOp::Sub {
            let t = self.new_tmp();
            if c_primeiro {
                self.emit(&format!("{} = fneg double {}", t, xv));
                xv = t;
            } else {
                self.emit(&format!("{} = fneg double {}", t, cv));
                cv = t;
            }
        }
        let t = self.new_tmp();
        self.emit(&format!(
            "{} = call contract double @llvm.fmuladd.f64(double {}, double {}, double {})",
            t, xv, yv, cv
        ));
        Some(Val {
            op: t,
            ty: Type::F64,
        })
    }

    /// Conta entre dois valores já calculados (usada também por `l[i] += v`).
    /// `line`: a linha que aparece no erro, se a conta estourar ou dividir por zero.
    fn binary_vals(&mut self, op: BinOp, a: Val, b: Val, ty: Type, line: usize) -> Val {
        use BinOp::*;
        if matches!(op, In | NotIn) {
            let t = self.contains(&a, &b);
            if op == In {
                return Val { op: t, ty };
            }
            let n = self.new_tmp();
            self.emit(&format!("{} = xor i1 {}, true", n, t));
            return Val { op: n, ty };
        }
        if a.ty == Type::Str {
            return self.str_binary(op, &a, &b);
        }
        let float = a.ty == Type::F64;

        // Operadores novos, tratados antes do match de baixo (que termina em
        // casos genéricos de comparação).
        let inst = match (op, float) {
            (Pow, false) => Some(format!(
                "call i64 @nyx_pow_i64(i64 {}, i64 {}, i64 {})",
                a.op, b.op, line
            )),
            (Pow, true) => Some(format!(
                "call double @llvm.pow.f64(double {}, double {})",
                a.op, b.op
            )),
            (FloorDiv, false) => Some(format!(
                "call i64 @nyx_floordiv_i64(i64 {}, i64 {}, i64 {})",
                a.op, b.op, line
            )),
            (FloorDiv, true) => {
                let q = self.new_tmp();
                self.emit(&format!("{} = fdiv double {}, {}", q, a.op, b.op));
                Some(format!("call double @llvm.floor.f64(double {})", q))
            }
            (FloatDiv, _) => {
                // converte para float o lado que for int, depois divide
                let x = self.as_float(a.clone());
                let y = self.as_float(b.clone());
                Some(format!("fdiv double {}, {}", x, y))
            }
            (BitAnd, _) => Some(format!("and i64 {}, {}", a.op, b.op)),
            (BitOr, _) => Some(format!("or i64 {}, {}", a.op, b.op)),
            (BitXor, _) => Some(format!("xor i64 {}, {}", a.op, b.op)),
            // Deslocar 64 bits ou mais (ou um número negativo de bits) para o programa.
            (Shl, _) => Some(format!(
                "call i64 @nyx_shl_i64(i64 {}, i64 {}, i64 {})",
                a.op, b.op, line
            )),
            (Shr, _) => Some(format!(
                "call i64 @nyx_shr_i64(i64 {}, i64 {}, i64 {})",
                a.op, b.op, line
            )),
            (Add, false) | (Sub, false) | (Mul, false) | (Div, false) | (Rem, false) => {
                // um dos lados é um número fixo? (veja @nyx_addk_i64)
                let fixed = a.op.parse::<i64>().is_ok() || b.op.parse::<i64>().is_ok();
                let f = match (op, fixed) {
                    (Add, false) => "add",
                    (Add, true) => "addk",
                    (Sub, false) => "sub",
                    (Sub, true) => "subk",
                    (Mul, false) => "mul",
                    (Mul, true) => "mulk",
                    (Div, _) => "div",
                    _ => "rem",
                };
                Some(format!(
                    "call i64 @nyx_{}_i64(i64 {}, i64 {}, i64 {})",
                    f, a.op, b.op, line
                ))
            }
            _ => None,
        };
        if let Some(inst) = inst {
            let t = self.new_tmp();
            self.emit(&format!("{} = {}", t, inst));
            return Val { op: t, ty };
        }

        let t = self.new_tmp();
        let lt = llty(&a.ty);
        let inst = match (op, float) {
            // `contract`: o LLVM pode juntar `a * b + c` numa instrução só
            // (FMA, multiplica e soma com um arredondamento só), como o C faz
            // por padrão. Veja "float" na SPEC.
            (Add, true) => format!("fadd contract double {}, {}", a.op, b.op),
            (Sub, true) => format!("fsub contract double {}, {}", a.op, b.op),
            (Mul, true) => format!("fmul contract double {}, {}", a.op, b.op),
            (Div, true) => format!("fdiv double {}, {}", a.op, b.op),
            (Rem, true) => format!("frem double {}, {}", a.op, b.op),
            (cmp, false) => {
                let cc = match cmp {
                    Eq => "eq",
                    Ne => "ne",
                    Lt => "slt",
                    Le => "sle",
                    Gt => "sgt",
                    Ge => "sge",
                    _ => unreachable!(),
                };
                format!("icmp {} {} {}, {}", cc, lt, a.op, b.op)
            }
            (cmp, true) => {
                let cc = match cmp {
                    Eq => "oeq",
                    Ne => "une",
                    Lt => "olt",
                    Le => "ole",
                    Gt => "ogt",
                    Ge => "oge",
                    _ => unreachable!(),
                };
                format!("fcmp {} double {}, {}", cc, a.op, b.op)
            }
        };
        self.emit(&format!("{} = {}", t, inst));
        Val { op: t, ty }
    }

    /// Operadores entre textos: + junta, == e != comparam bytes, < <= > >=
    /// comparam em ordem alfabética.
    fn str_binary(&mut self, op: BinOp, a: &Val, b: &Val) -> Val {
        let args = format!("%nyx.str {}, %nyx.str {}", a.op, b.op);
        let t = self.new_tmp();
        if op == BinOp::Add {
            self.emit(&format!("{} = call %nyx.str @nyx_str_concat({})", t, args));
            return Val {
                op: t,
                ty: Type::Str,
            };
        }
        if matches!(op, BinOp::Eq | BinOp::Ne) {
            self.emit(&format!("{} = call i1 @nyx_str_eq({})", t, args));
            if op == BinOp::Eq {
                return Val {
                    op: t,
                    ty: Type::Bool,
                };
            }
            let n = self.new_tmp();
            self.emit(&format!("{} = xor i1 {}, true", n, t));
            return Val {
                op: n,
                ty: Type::Bool,
            };
        }
        self.emit(&format!("{} = call i32 @nyx_str_cmp({})", t, args));
        let cc = match op {
            BinOp::Lt => "slt",
            BinOp::Le => "sle",
            BinOp::Gt => "sgt",
            _ => "sge",
        };
        let r = self.new_tmp();
        self.emit(&format!("{} = icmp {} i32 {}, 0", r, cc, t));
        Val {
            op: r,
            ty: Type::Bool,
        }
    }

    /// Devolve o valor como float: se for int, converte com `sitofp`.
    fn as_float(&mut self, v: Val) -> String {
        if v.ty == Type::F64 {
            return v.op;
        }
        let t = self.new_tmp();
        self.emit(&format!("{} = sitofp i64 {} to double", t, v.op));
        t
    }

    /// `a and b` só avalia b se a for verdadeiro; `a or b` só se a for falso.
    fn short_circuit(&mut self, op: BinOp, l: &Expr, r: &Expr) -> Val {
        let a = self.expr(l);
        let from_left = self.cur_block.clone();
        let rhs = self.new_label("rhs");
        let end = self.new_label("logic");
        let (on_true, on_false, short_val) = if op == BinOp::And {
            (rhs.clone(), end.clone(), "false")
        } else {
            (end.clone(), rhs.clone(), "true")
        };
        self.terminate(&format!(
            "br i1 {}, label %{}, label %{}",
            a.op, on_true, on_false
        ));
        self.start_block(&rhs);
        let b = self.expr(r);
        let from_right = self.cur_block.clone();
        self.terminate(&format!("br label %{}", end));
        self.start_block(&end);
        let t = self.new_tmp();
        self.emit(&format!(
            "{} = phi i1 [ {}, %{} ], [ {}, %{} ]",
            t, short_val, from_left, b.op, from_right
        ));
        Val {
            op: t,
            ty: Type::Bool,
        }
    }

    /// As funções embutidas de um argumento: int, float, len, str, ord, chr.
    fn builtin(&mut self, name: &str, v: Val, ty: Type, line: usize) -> Val {
        let t = self.new_tmp();
        match (name, &v.ty) {
            ("int", Type::F64) => self.emit(&format!(
                "{} = call i64 @nyx_f64_to_i64(double {}, i64 {})",
                t, v.op, line
            )),
            ("float", Type::I64) => self.emit(&format!("{} = sitofp i64 {} to double", t, v.op)),
            ("str", Type::Str) => return v,
            ("len", Type::Dict(..)) => {
                self.emit(&format!("{} = load i64, ptr {}", t, v.op));
            }
            ("len", Type::List(_)) => {
                let pn = self.new_tmp();
                self.emit(&format!(
                    "{} = getelementptr %nyx.list, ptr {}, i32 0, i32 1",
                    pn, v.op
                ));
                self.emit(&format!("{} = load i64, ptr {}{}", t, pn, TB_TAM_LE));
            }
            ("len", _) => self.emit(&format!(
                "{} = call i64 @nyx_texto_tam(%nyx.str {})",
                t, v.op
            )),
            ("int", _) | ("float", _) | ("ord", _) => {
                // texto -> número, no runtime (que mostra a linha se falhar)
                let f = match name {
                    "int" => "i64 @nyx_texto_int",
                    "float" => "double @nyx_texto_float",
                    _ => "i64 @nyx_texto_ord",
                };
                self.emit(&format!(
                    "{} = call {}(%nyx.str {}, i64 {})",
                    t, f, v.op, line
                ));
            }
            ("chr", _) => {
                // ASCII (0 a 127): o texto de 1 byte na forma curta, sem
                // chamar o runtime. O resto vai para o runtime, que monta o
                // UTF-8 ou para o programa se o número não for caractere.
                let (asc, s1, s2) = (self.new_tmp(), self.new_tmp(), self.new_tmp());
                let (l_asc, l_rt, l_fim) = (
                    self.new_label("chr_ascii"),
                    self.new_label("chr_runtime"),
                    self.new_label("chr_fim"),
                );
                self.emit(&format!("{} = icmp ult i64 {}, 128", asc, v.op));
                self.terminate(&format!("br i1 {}, label %{}, label %{}", asc, l_asc, l_rt));
                self.start_block(&l_asc);
                self.emit(&format!(
                    "{} = call %nyx.str @nyx_texto_um(i64 {})",
                    s1, v.op
                ));
                self.terminate(&format!("br label %{}", l_fim));
                self.start_block(&l_rt);
                self.emit(&format!(
                    "call void @nyx_chr(i64 {}, i64 {}, ptr %nyx.tmp)",
                    v.op, line
                ));
                self.emit(&format!("{} = load %nyx.str, ptr %nyx.tmp", s2));
                self.terminate(&format!("br label %{}", l_fim));
                self.start_block(&l_fim);
                self.emit(&format!(
                    "{} = phi %nyx.str [ {}, %{} ], [ {}, %{} ]",
                    t, s1, l_asc, s2, l_rt
                ));
            }
            _ => {
                // str(int), str(float), str(bool)
                let (f, arg) = match v.ty {
                    Type::I64 => ("nyx_str_from_i64", "i64"),
                    Type::F64 => ("nyx_str_from_f64", "double"),
                    _ => ("nyx_str_from_bool", "i1 zeroext"),
                };
                self.emit(&format!("call void @{}({} {}, ptr %nyx.tmp)", f, arg, v.op));
                self.emit(&format!("{} = load %nyx.str, ptr %nyx.tmp", t));
            }
        }
        Val { op: t, ty }
    }

    /// Um texto escrito no programa, como constante do IR, na forma certa
    /// (veja HELPERS): de 1 a 8 bytes, a forma curta, com os bytes no lugar
    /// do endereço; senão, um global com os bytes.
    fn texto_fixo(&mut self, s: &str) -> String {
        let b = s.as_bytes();
        match b.len() {
            0 => "zeroinitializer".to_string(),
            1..=8 => {
                let mut x: u64 = 0;
                for (i, c) in b.iter().enumerate() {
                    x |= (*c as u64) << (8 * i);
                }
                format!(
                    "{{ ptr inttoptr (i64 {} to ptr), i64 {} }}",
                    x as i64,
                    (b.len() as u64 | (1 << 63)) as i64
                )
            }
            n => {
                self.strings.push(s.to_string());
                format!("{{ ptr @.str.{}, i64 {} }}", self.strings.len() - 1, n)
            }
        }
    }

    fn call(&mut self, id: usize, line: usize, name: &str, args: &[Expr], ty: Type) -> Val {
        match name {
            "print" => {
                // primeiro calcula todos os argumentos, depois imprime (como
                // no Python): em print(f(), g()), se g também imprime, a
                // linha de g sai antes desta
                let vals: Vec<Val> = args.iter().map(|a| self.expr(a)).collect();
                for (i, v) in vals.iter().enumerate() {
                    if i > 0 {
                        self.emit("call void @nyx_print_sep()");
                    }
                    self.print_value(v, false);
                }
                self.emit("call void @nyx_print_end()");
                Val {
                    op: String::new(),
                    ty: Type::Unit,
                }
            }
            "int" | "float" | "len" | "str" | "ord" | "chr" => {
                let v = self.expr(&args[0]);
                self.builtin(name, v, ty, line)
            }
            "sqrt" => {
                // raiz quadrada: uma instrução do processador (sqrtsd); a
                // raiz de um negativo dá nan, como manda o IEEE
                let v = self.expr(&args[0]);
                let t = self.new_tmp();
                self.emit(&format!(
                    "{} = call double @llvm.sqrt.f64(double {})",
                    t, v.op
                ));
                Val { op: t, ty }
            }
            "byte" => {
                // o byte i do texto, como número de 0 a 255: s[i] (com a
                // conferência de limites), que é um texto de 1 byte
                let s = self.expr(&args[0]);
                let i = self.indice(&args[1]);
                let (c, p, t) = (self.new_tmp(), self.new_tmp(), self.new_tmp());
                self.emit(&format!(
                    "{} = call %nyx.str @nyx_str_index{}(%nyx.str {}, i64 {}, i64 {})",
                    c, i.fim, s.op, i.op, line
                ));
                // o texto de tamanho 1 está na forma curta: o byte é o
                // próprio primeiro campo
                self.emit(&format!("{} = extractvalue %nyx.str {}, 0", p, c));
                self.emit(&format!("{} = ptrtoint ptr {} to i64", t, p));
                Val { op: t, ty }
            }
            "read_file" | "write_file" | "args" | "exit" | "run" => {
                let vals: Vec<Val> = args.iter().map(|a| self.expr(a)).collect();
                // textos vão inteiros para nyx_texto_<nome> (veja HELPERS),
                // que os abre e chama o runtime
                let mut parts = Vec::new();
                for v in &vals {
                    parts.push(format!("{} {}", llty(&v.ty), v.op));
                }
                let textos = matches!(name, "read_file" | "write_file" | "run");
                if textos {
                    parts.push(format!("i64 {}", line));
                }
                let t = self.new_tmp();
                let pre = if textos { "nyx_texto_" } else { "nyx_" };
                let call = format!("@{}{}({}", pre, name, parts.join(", "));
                match name {
                    "read_file" => {
                        self.emit(&format!("call void {}, ptr %nyx.tmp)", call));
                        self.emit(&format!("{} = load %nyx.str, ptr %nyx.tmp", t));
                    }
                    "args" => self.emit(&format!("{} = call ptr {})", t, call)),
                    "run" => self.emit(&format!("{} = call i64 {})", t, call)),
                    _ => self.emit(&format!("call void {})", call)),
                }
                Val { op: t, ty }
            }
            _ if self.checked.structs.iter().any(|s| s.name == name) => {
                self.construct(name, args, ty)
            }
            _ => {
                let vals: Vec<Val> = args.iter().map(|a| self.expr(a)).collect();
                let arglist: Vec<String> = vals
                    .iter()
                    .map(|v| format!("{} {}", llty(&v.ty), v.op))
                    .collect();
                // Chamada a si mesma dentro de uma função recursiva: vai para a outra cópia.
                let target = match &self.self_call {
                    Some((me, other)) if *me == self.checked.call_targets[&id] => other.clone(),
                    _ => fn_symbol(&self.checked.call_targets[&id]),
                };
                if ty == Type::Unit {
                    self.emit(&format!("call void {}({})", target, arglist.join(", ")));
                    Val {
                        op: String::new(),
                        ty,
                    }
                } else {
                    let t = self.new_tmp();
                    self.emit(&format!(
                        "{} = call {} {}({})",
                        t,
                        llty(&ty),
                        target,
                        arglist.join(", ")
                    ));
                    Val { op: t, ty }
                }
            }
        }
    }
}
