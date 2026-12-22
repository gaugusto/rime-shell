//! Conjuntos de arquivos `NOME.conf` nomeados: temas e perfis compartilham este código.
//!
//! Um conjunto tem embutidos (texto dentro do binário), uma pasta do usuário com um `NOME.conf`
//! por item e um arquivo de estado com o nome selecionado (uma linha). Os embutidos aparecem na
//! lista mesmo sem arquivo; se a pasta tem um arquivo com o mesmo nome, ele vale.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// Descrição de um conjunto: `noun` aparece nas mensagens ("tema", "perfil"), `default` é o item
/// usado sem seleção e `builtins` são os embutidos (nome, texto do `.conf`).
pub(crate) struct Set {
    pub noun: &'static str,
    pub default: &'static str,
    pub builtins: &'static [(&'static str, &'static str)],
}

/// Nome válido: minúsculas, dígitos, `-` e `_`; começa com letra ou dígito.
/// Isso impede caminhos como `../algo` e nomes com espaço ou maiúsculas.
pub(crate) fn is_valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    let first_ok = chars.next().is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    first_ok
        && name.len() <= 64
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

/// Texto de um embutido, se existir.
pub(crate) fn builtin(set: &Set, name: &str) -> Option<&'static str> {
    set.builtins.iter().find(|(n, _)| *n == name).map(|(_, text)| *text)
}

/// Nomes disponíveis, ordenados: união dos embutidos e dos `NOME.conf` válidos da pasta.
pub(crate) fn list_in(set: &Set, dir: Option<&Path>) -> Vec<String> {
    let mut names: BTreeSet<String> = set.builtins.iter().map(|(n, _)| n.to_string()).collect();
    if let Some(dir) = dir {
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let is_conf = path.extension().is_some_and(|e| e == "conf") && path.is_file();
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()).filter(|s| is_conf && is_valid_name(s)) {
                names.insert(stem.to_string());
            }
        }
    }
    names.into_iter().collect()
}

/// Lê o nome selecionado: primeira linha não vazia do arquivo de estado.
pub(crate) fn read_selected(state: Option<&Path>) -> Option<String> {
    let text = fs::read_to_string(state?).ok()?;
    text.lines().map(str::trim).find(|l| !l.is_empty()).map(str::to_string)
}

/// Nome selecionado, sem verificar se existe. Sem seleção, vale o padrão do conjunto.
pub(crate) fn current_in(set: &Set, state: Option<&Path>) -> String {
    read_selected(state).unwrap_or_else(|| set.default.to_string())
}

/// Grava `name` como seleção. Erro se o nome for inválido ou o item não existir. A gravação é
/// atômica (arquivo temporário + rename) e cria a pasta de estado se faltar.
pub(crate) fn set_in(set: &Set, dir: Option<&Path>, state: Option<&Path>, name: &str) -> Result<(), String> {
    let name = name.trim();
    if !is_valid_name(name) {
        return Err(format!("nome de {} inválido: {name} (use letras minúsculas, dígitos, - e _)", set.noun));
    }
    if !list_in(set, dir).iter().any(|n| n == name) {
        return Err(format!("{} inexistente: {name}", set.noun));
    }
    let state = state.ok_or("não foi possível achar a pasta de estado (HOME não definido)")?;
    if let Some(parent) = state.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let tmp = state.with_extension("tmp");
    fs::write(&tmp, format!("{name}\n")).map_err(|e| format!("{}: {e}", tmp.display()))?;
    fs::rename(&tmp, state).map_err(|e| format!("{}: {e}", state.display()))
}

/// Seleciona o item seguinte ao atual, na ordem de [`list_in`], voltando ao primeiro depois do
/// último. Se o atual não estiver na lista, vai para o primeiro. Devolve o nome escolhido.
pub(crate) fn next_in(set: &Set, dir: Option<&Path>, state: Option<&Path>) -> Result<String, String> {
    let names = list_in(set, dir);
    let current = current_in(set, state);
    let next = match names.iter().position(|n| *n == current) {
        Some(i) => names[(i + 1) % names.len()].clone(),
        None => names.first().cloned().ok_or_else(|| format!("nenhum {} disponível", set.noun))?,
    };
    set_in(set, dir, state, &next)?;
    Ok(next)
}
