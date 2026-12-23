//! Lógica do menu de energia em funções puras, sem interface: a lista de ações, a seleção
//! (com volta ao início), a confirmação de duas etapas e a tradução das teclas.

/// Ações do menu. A ordem padrão é a de [`ActionId::ALL`]; o `.conf` pode trocá-la.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionId {
    Logout,
    Suspend,
    Reboot,
    Poweroff,
}

impl ActionId {
    pub const ALL: [ActionId; 4] = [ActionId::Logout, ActionId::Suspend, ActionId::Reboot, ActionId::Poweroff];

    /// Nome no `.conf`: a seção `[action.NOME]` e os valores de `order` e `selected`.
    pub fn name(self) -> &'static str {
        match self {
            ActionId::Logout => "logout",
            ActionId::Suspend => "suspend",
            ActionId::Reboot => "reboot",
            ActionId::Poweroff => "poweroff",
        }
    }

    /// Lê o nome do `.conf` (sem diferenciar maiúsculas).
    pub fn parse(name: &str) -> Option<Self> {
        let name = name.trim().to_ascii_lowercase();
        Self::ALL.into_iter().find(|a| a.name() == name)
    }
}

/// Como os botões se dispõem. Com `Row`, as setas para cima e para baixo não fazem nada; com
/// `Column` e `Grid`, elas andam uma linha (na coluna, um botão; na grade, `columns` botões).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    Row,
    Column,
    Grid { columns: usize },
}

/// Uma posição do menu: a ação, a tecla de atalho (se houver) e se pede confirmação.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slot {
    pub action: ActionId,
    pub key: Option<char>,
    pub confirm: bool,
}

/// Tecla já traduzida da interface (`Tab` e `Shift+Tab` viram `Tab` e `BackTab`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Escape,
    Left,
    Right,
    Up,
    Down,
    Tab,
    BackTab,
    Enter,
    Space,
    /// Letra digitada, em minúsculas.
    Char(char),
}

impl Key {
    /// Teclas que ativam um botão (Enter, espaço e letras). As outras só movem a seleção ou
    /// fecham o menu.
    pub fn activates(self) -> bool {
        matches!(self, Key::Enter | Key::Space | Key::Char(_))
    }
}

/// Tradução de Ctrl+letra para a navegação no estilo do vim: Ctrl+h volta um botão
/// (como `Left`) e Ctrl+l avança (como `Right`). Não diferencia maiúsculas (Ctrl+Shift+H
/// também vale). `extra` indica Alt ou Super, que anulam o atalho. Qualquer outra letra, ou
/// qualquer combinação com Alt ou Super, devolve `None`: quem chama deve ignorar a tecla.
pub fn ctrl_key(c: char, extra: bool) -> Option<Key> {
    if extra {
        return None;
    }
    match c.to_ascii_lowercase() {
        'h' => Some(Key::Left),
        'l' => Some(Key::Right),
        _ => None,
    }
}

/// O que a interface deve fazer depois de uma entrada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Nada a fazer (a seleção pode ter mudado).
    Nothing,
    /// Fecha o menu.
    Close,
    /// Botão colocado em "confirmar": a próxima ativação dele executa a ação.
    Armed,
    /// Executa a ação.
    Run(ActionId),
}

/// Aparência de um botão, conforme o estado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonState {
    Normal,
    Selected,
    Confirm,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Menu {
    slots: Vec<Slot>,
    selected: usize,
    armed: Option<usize>,
    layout: Layout,
}

/// Posição depois de descer (`down`) ou subir uma linha com `cols` botões por linha. Quem sai
/// pela ponta volta do outro lado, na mesma coluna: descendo da última linha cai na primeira;
/// subindo da primeira vai à última linha que tem a coluna. Com `cols` = 1 é a coluna.
fn vertical_step(selected: usize, len: usize, cols: usize, down: bool) -> usize {
    if len == 0 {
        return 0;
    }
    let cols = cols.max(1);
    if down {
        if selected + cols < len { selected + cols } else { selected % cols }
    } else if selected >= cols {
        selected - cols
    } else {
        let target = ((len - 1) / cols) * cols + selected % cols;
        if target < len { target } else { target - cols }
    }
}

impl Menu {
    /// Menu com as posições dadas. Se `selected` não estiver na lista, começa na primeira.
    pub fn new(slots: Vec<Slot>, selected: ActionId, layout: Layout) -> Self {
        let selected = slots.iter().position(|s| s.action == selected).unwrap_or(0);
        Self { slots, selected, armed: None, layout }
    }

    /// Botão em "confirmar", se houver.
    pub fn armed(&self) -> Option<usize> {
        self.armed
    }

    /// Posição selecionada.
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// Posição que a tecla `key` ativaria: a selecionada (Enter e espaço) ou a da letra. `None`
    /// para as teclas que não ativam nada.
    pub fn target(&self, key: Key) -> Option<usize> {
        match key {
            Key::Enter | Key::Space => Some(self.selected),
            Key::Char(c) => self.index_for_key(c),
            _ => None,
        }
    }

    pub fn state(&self, index: usize) -> ButtonState {
        if self.armed == Some(index) {
            ButtonState::Confirm
        } else if self.selected == index {
            ButtonState::Selected
        } else {
            ButtonState::Normal
        }
    }

    /// Seleciona uma posição (o ponteiro sobre um botão faz isso). Trocar de posição cancela a
    /// confirmação pendente; escolher a mesma não faz nada.
    pub fn select(&mut self, index: usize) {
        if index < self.slots.len() && index != self.selected {
            self.selected = index;
            self.armed = None;
        }
    }

    /// Anda `delta` posições, dando a volta nas pontas. Cancela a confirmação pendente.
    pub fn move_by(&mut self, delta: isize) {
        let len = self.slots.len() as isize;
        if len == 0 {
            return;
        }
        self.selected = (self.selected as isize + delta).rem_euclid(len) as usize;
        self.armed = None;
    }

    /// Anda uma linha para cima ou para baixo (veja [`Layout`]). Cancela a confirmação pendente.
    pub fn move_vertical(&mut self, down: bool) {
        let cols = match self.layout {
            Layout::Row => return,
            Layout::Column => 1,
            Layout::Grid { columns } => columns,
        };
        self.selected = vertical_step(self.selected, self.slots.len(), cols, down);
        self.armed = None;
    }

    /// Ativa uma posição. Com confirmação, a primeira ativação só arma o botão; a segunda (do
    /// mesmo botão) executa. Ativar outro botão arma o novo e cancela o anterior.
    pub fn activate(&mut self, index: usize) -> Outcome {
        let Some(slot) = self.slots.get(index).copied() else {
            return Outcome::Nothing;
        };
        self.selected = index;
        if slot.confirm && self.armed != Some(index) {
            self.armed = Some(index);
            return Outcome::Armed;
        }
        self.armed = None;
        Outcome::Run(slot.action)
    }

    /// Trata uma tecla: setas e Tab movem a seleção, Enter e espaço ativam a selecionada, a
    /// letra de um botão o ativa e Esc fecha.
    pub fn key(&mut self, key: Key) -> Outcome {
        match key {
            Key::Escape => Outcome::Close,
            Key::Left | Key::BackTab => {
                self.move_by(-1);
                Outcome::Nothing
            }
            Key::Right | Key::Tab => {
                self.move_by(1);
                Outcome::Nothing
            }
            Key::Up | Key::Down => {
                self.move_vertical(key == Key::Down);
                Outcome::Nothing
            }
            Key::Enter | Key::Space => self.activate(self.selected),
            Key::Char(c) => match self.index_for_key(c) {
                Some(index) => self.activate(index),
                None => Outcome::Nothing,
            },
        }
    }

    /// Posição com a tecla de atalho `c` (sem diferenciar maiúsculas).
    fn index_for_key(&self, c: char) -> Option<usize> {
        let c = c.to_lowercase().next().unwrap_or(c);
        self.slots.iter().position(|s| s.key == Some(c))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(action: ActionId, key: Option<char>, confirm: bool) -> Slot {
        Slot { action, key, confirm }
    }

    /// Mesmo layout do padrão: sair, suspender, reiniciar e desligar, em linha.
    fn default_menu(selected: ActionId) -> Menu {
        menu_with(selected, Layout::Row, 4)
    }

    /// `n` botões (com sair e suspender primeiro), com a disposição dada.
    fn menu_with(selected: ActionId, layout: Layout, n: usize) -> Menu {
        let all = [
            slot(ActionId::Logout, Some('l'), true),
            slot(ActionId::Suspend, Some('s'), false),
            slot(ActionId::Reboot, Some('r'), true),
            slot(ActionId::Poweroff, Some('d'), true),
        ];
        Menu::new(all[..n.min(4)].to_vec(), selected, layout)
    }

    #[test]
    fn nomes_das_acoes() {
        for a in ActionId::ALL {
            assert_eq!(ActionId::parse(a.name()), Some(a));
        }
        assert_eq!(ActionId::parse(" Reboot "), Some(ActionId::Reboot));
        assert_eq!(ActionId::parse("hibernar"), None);
    }

    #[test]
    fn selecao_inicial_e_fallback() {
        assert_eq!(default_menu(ActionId::Reboot).selected, 2);
        let sem_suspender = Menu::new(vec![slot(ActionId::Logout, None, true)], ActionId::Suspend, Layout::Row);
        assert_eq!(sem_suspender.selected, 0);
    }

    #[test]
    fn setas_e_tab_dao_a_volta() {
        let mut m = default_menu(ActionId::Logout);
        assert_eq!(m.key(Key::Left), Outcome::Nothing);
        assert_eq!(m.selected, 3);
        assert_eq!(m.key(Key::Right), Outcome::Nothing);
        assert_eq!(m.selected, 0);
        m.key(Key::Tab);
        m.key(Key::Tab);
        assert_eq!(m.selected, 2);
        m.key(Key::BackTab);
        assert_eq!(m.selected, 1);
    }

    #[test]
    fn sem_confirmacao_executa_direto() {
        let mut m = default_menu(ActionId::Suspend);
        assert_eq!(m.key(Key::Enter), Outcome::Run(ActionId::Suspend));
        assert_eq!(m.key(Key::Space), Outcome::Run(ActionId::Suspend));
        assert_eq!(m.armed(), None);
    }

    #[test]
    fn com_confirmacao_a_segunda_ativacao_executa() {
        let mut m = default_menu(ActionId::Reboot);
        assert_eq!(m.key(Key::Enter), Outcome::Armed);
        assert_eq!(m.state(2), ButtonState::Confirm);
        assert_eq!(m.key(Key::Enter), Outcome::Run(ActionId::Reboot));
        assert_eq!(m.armed(), None);
    }

    #[test]
    fn mover_a_selecao_cancela_a_confirmacao() {
        let mut m = default_menu(ActionId::Poweroff);
        m.key(Key::Enter);
        assert_eq!(m.armed(), Some(3));
        m.key(Key::Left);
        assert_eq!(m.armed(), None);
        assert_eq!(m.key(Key::Enter), Outcome::Armed);
        // Voltar ao mesmo botão pela seleção também cancela: a confirmação começa de novo.
        m.key(Key::Right);
        m.key(Key::Left);
        assert_eq!(m.key(Key::Enter), Outcome::Armed);
    }

    #[test]
    fn ativar_outro_botao_cancela_o_armado() {
        let mut m = default_menu(ActionId::Logout);
        assert_eq!(m.activate(0), Outcome::Armed);
        assert_eq!(m.activate(3), Outcome::Armed);
        assert_eq!(m.armed(), Some(3));
        assert_eq!(m.selected, 3);
        assert_eq!(m.activate(3), Outcome::Run(ActionId::Poweroff));
    }

    #[test]
    fn ponteiro_sobre_o_mesmo_botao_nao_cancela() {
        let mut m = default_menu(ActionId::Logout);
        m.activate(0);
        m.select(0);
        assert_eq!(m.armed(), Some(0));
        m.select(1);
        assert_eq!(m.armed(), None);
        assert_eq!(m.selected, 1);
        m.select(99);
        assert_eq!(m.selected, 1);
    }

    #[test]
    fn letras_ativam_sem_diferenciar_maiusculas() {
        let mut m = default_menu(ActionId::Logout);
        assert_eq!(m.key(Key::Char('s')), Outcome::Run(ActionId::Suspend));
        assert_eq!(m.key(Key::Char('d')), Outcome::Armed);
        assert_eq!(m.selected, 3);
        assert_eq!(m.key(Key::Char('D')), Outcome::Run(ActionId::Poweroff));
        assert_eq!(m.key(Key::Char('x')), Outcome::Nothing);
    }

    #[test]
    fn ctrl_hl_navega_como_setas() {
        assert_eq!(ctrl_key('h', false), Some(Key::Left));
        assert_eq!(ctrl_key('H', false), Some(Key::Left));
        assert_eq!(ctrl_key('l', false), Some(Key::Right));
        assert_eq!(ctrl_key('L', false), Some(Key::Right));
        let mut m = default_menu(ActionId::Logout);
        assert_eq!(m.key(ctrl_key('l', false).unwrap()), Outcome::Nothing);
        assert_eq!(m.selected, 1);
        assert_eq!(m.key(ctrl_key('H', false).unwrap()), Outcome::Nothing);
        assert_eq!(m.selected, 0);
    }

    #[test]
    fn ctrl_l_nao_ativa_o_atalho_da_letra() {
        // Ctrl+l tem de mover a seleção, nunca virar `Char('l')` (que ativaria Sair).
        assert_ne!(ctrl_key('l', false), Some(Key::Char('l')));
        let mut m = default_menu(ActionId::Suspend);
        let outcome = m.key(ctrl_key('l', false).unwrap());
        assert_ne!(outcome, Outcome::Armed);
        assert_ne!(outcome, Outcome::Run(ActionId::Logout));
        assert_eq!(m.armed(), None);
    }

    #[test]
    fn ctrl_com_outras_teclas_e_alt_super_sao_ignoradas() {
        for c in ['a', 's', 'd', 'r', 'x', '1', ' ', 'j', 'k'] {
            assert_eq!(ctrl_key(c, false), None);
        }
        for c in ['h', 'l'] {
            assert_eq!(ctrl_key(c, true), None);
        }
    }

    #[test]
    fn alvo_da_tecla_e_quais_teclas_ativam() {
        let m = default_menu(ActionId::Suspend);
        assert_eq!(m.target(Key::Enter), Some(1));
        assert_eq!(m.target(Key::Space), Some(1));
        assert_eq!(m.target(Key::Char('d')), Some(3));
        assert_eq!(m.target(Key::Char('x')), None);
        assert_eq!(m.target(Key::Left), None);
        assert_eq!(m.selected(), 1);
        for key in [Key::Enter, Key::Space, Key::Char('l')] {
            assert!(key.activates(), "{key:?}");
        }
        for key in [Key::Escape, Key::Left, Key::Right, Key::Up, Key::Down, Key::Tab, Key::BackTab] {
            assert!(!key.activates(), "{key:?}");
        }
    }

    #[test]
    fn esc_fecha() {
        let mut m = default_menu(ActionId::Logout);
        m.key(Key::Enter);
        assert_eq!(m.key(Key::Escape), Outcome::Close);
    }

    #[test]
    fn estados_dos_botoes() {
        let mut m = default_menu(ActionId::Suspend);
        assert_eq!(m.state(1), ButtonState::Selected);
        assert_eq!(m.state(0), ButtonState::Normal);
        m.move_by(-1);
        m.activate(0);
        assert_eq!(m.state(0), ButtonState::Confirm);
        assert_eq!(m.state(1), ButtonState::Normal);
    }

    #[test]
    fn linha_ignora_setas_para_cima_e_baixo() {
        let mut m = default_menu(ActionId::Suspend);
        assert_eq!(m.key(Key::Down), Outcome::Nothing);
        assert_eq!(m.key(Key::Up), Outcome::Nothing);
        assert_eq!(m.selected, 1);
    }

    #[test]
    fn coluna_desce_e_sobe_com_volta() {
        let mut m = menu_with(ActionId::Logout, Layout::Column, 4);
        m.key(Key::Down);
        assert_eq!(m.selected, 1);
        m.key(Key::Down);
        m.key(Key::Down);
        m.key(Key::Down);
        assert_eq!(m.selected, 0, "descer da última volta à primeira");
        m.key(Key::Up);
        assert_eq!(m.selected, 3, "subir da primeira vai à última");
        // Na coluna, as setas para os lados continuam andando um botão.
        m.key(Key::Right);
        assert_eq!(m.selected, 0);
    }

    #[test]
    fn grade_desce_e_sobe_pela_mesma_coluna() {
        // Grade de 2 colunas com 4 botões: [0 1] [2 3].
        let mut m = menu_with(ActionId::Logout, Layout::Grid { columns: 2 }, 4);
        m.key(Key::Down);
        assert_eq!(m.selected, 2);
        m.key(Key::Down);
        assert_eq!(m.selected, 0, "descer da última linha volta à primeira, na mesma coluna");
        m.key(Key::Up);
        assert_eq!(m.selected, 2);
        m.key(Key::Right);
        assert_eq!(m.selected, 3);
        m.key(Key::Up);
        assert_eq!(m.selected, 1);
    }

    #[test]
    fn grade_incompleta_sobe_para_a_coluna_que_existe() {
        // 3 botões em grade de 2: [0 1] [2]. Subir do 1 cairia no 3, que não existe: a última
        // linha não tem a coluna 1, então sobe para a linha de cima, na mesma coluna (1).
        let mut m = menu_with(ActionId::Logout, Layout::Grid { columns: 2 }, 3);
        m.move_by(1);
        assert_eq!(m.selected, 1);
        m.key(Key::Up);
        assert_eq!(m.selected, 1);
    }

    #[test]
    fn vertical_nunca_sai_do_intervalo() {
        for n in 1..=4 {
            for cols in 1..=4 {
                for sel in 0..n {
                    for down in [true, false] {
                        assert!(vertical_step(sel, n, cols, down) < n, "{sel} {n} {cols} {down}");
                    }
                }
            }
        }
    }

    #[test]
    fn mover_na_vertical_cancela_a_confirmacao() {
        let mut m = menu_with(ActionId::Logout, Layout::Column, 4);
        m.key(Key::Enter);
        assert_eq!(m.armed(), Some(0));
        m.key(Key::Down);
        assert_eq!(m.armed(), None);
    }
}
