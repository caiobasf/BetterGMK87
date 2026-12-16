//! Decide quando trocar a tela por causa do Claude Code, respeitando um intervalo mínimo
//! entre gravações (cada troca grava a config do teclado; veja o spike S4).
//!
//! Só guarda o **último** destino pedido: se vários estados chegam dentro do intervalo, só o
//! final é aplicado, e nada é gravado se a tela já está nele.

use std::time::{Duration, Instant};

use crate::claude::{ClaudeSettings, ClaudeState};
use crate::screens::Target;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Poll {
    /// Nada a fazer.
    Idle,
    /// Gravar este modo agora.
    WriteNow(Target, ClaudeState),
    /// Há uma troca pendente; tente de novo neste instante.
    WaitUntil(Instant),
}

#[derive(Debug, Default)]
pub struct AutoSwitch {
    settings: ClaudeSettings,
    pending: Option<(Target, ClaudeState)>,
    last_write: Option<Instant>,
    /// Até quando as trocas automáticas esperam (depois do atalho de teclado).
    held_until: Option<Instant>,
    last_state: Option<ClaudeState>,
    /// O usuário escolheu a tela durante `last_state`: repetições desse estado não a desfazem.
    manual: bool,
}

impl AutoSwitch {
    pub fn new(settings: ClaudeSettings) -> Self {
        Self {
            settings,
            ..Self::default()
        }
    }

    pub fn settings(&self) -> &ClaudeSettings {
        &self.settings
    }

    pub fn set_settings(&mut self, settings: ClaudeSettings) {
        if !settings.enabled {
            self.pending = None;
        }
        self.manual = false;
        self.settings = settings;
    }

    /// Um estado chegou dos hooks. Devolve o modo que ele pede (se pede algum).
    pub fn on_state(&mut self, state: ClaudeState) -> Option<Target> {
        // Os hooks repetem o mesmo estado a cada ferramenta usada.
        let repeated = self.last_state.replace(state) == Some(state);
        if !repeated {
            self.manual = false;
        }
        if !self.settings.enabled {
            return None;
        }
        if self.manual {
            return self.settings.choice(state).target();
        }
        // "não mudar" também cancela um destino antigo que ainda não foi aplicado.
        let mode = self.settings.choice(state).target();
        self.pending = mode.map(|m| (m, state));
        mode
    }

    /// Qualquer gravação de config no teclado (automática ou do usuário).
    pub fn note_write(&mut self, at: Instant) {
        self.last_write = Some(at);
    }

    /// A troca não chegou ao teclado (dormindo, sem cabo): tenta de novo depois do intervalo, se
    /// nenhum estado mais novo aparecer antes.
    pub fn retry(&mut self, target: Target, state: ClaudeState, at: Instant) {
        self.pending.get_or_insert((target, state));
        self.last_write = Some(at);
    }

    /// O usuário escolheu um modo na mão: isso vale até o estado do Claude mudar.
    pub fn choose_manually(&mut self) {
        self.manual = true;
        self.pending = None;
    }

    /// Segura as trocas automáticas até `until` (o estado mais novo continua guardado e é
    /// aplicado depois).
    pub fn hold_until(&mut self, until: Instant) {
        self.held_until = Some(until);
    }

    #[cfg(test)]
    pub fn pending(&self) -> Option<(Target, ClaudeState)> {
        self.pending
    }

    /// A partir de quando uma troca pode ser gravada.
    fn ready_at(&self) -> Option<Instant> {
        let interval = self.last_write.map(|t| t + self.settings.min_interval());
        match (interval, self.held_until) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        }
    }

    pub fn poll(&mut self, current: Option<Target>, now: Instant) -> Poll {
        let Some((mode, state)) = self.pending else {
            return Poll::Idle;
        };
        // Durante a pausa a tela pode mudar na mão; a comparação só vale depois dela.
        if let Some(held) = self.held_until.filter(|h| now < *h) {
            return Poll::WaitUntil(self.ready_at().unwrap_or(held).max(held));
        }
        if current == Some(mode) {
            self.pending = None;
            return Poll::Idle;
        }
        if let Some(ready) = self.ready_at() {
            if now < ready {
                return Poll::WaitUntil(ready);
            }
        }
        self.pending = None;
        Poll::WriteNow(mode, state)
    }

    /// Quanto esperar até o próximo `poll` útil (para o laço da thread).
    pub fn next_wake(&self, now: Instant) -> Option<Duration> {
        self.pending?;
        Some(self.ready_at()?.saturating_duration_since(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::claude::ScreenChoice;

    fn settings(interval: u32) -> ClaudeSettings {
        ClaudeSettings {
            min_interval_s: interval,
            ..ClaudeSettings::default()
        }
    }

    #[test]
    fn first_change_is_immediate_and_same_mode_is_skipped() {
        let t0 = Instant::now();
        let mut a = AutoSwitch::new(settings(10));
        a.on_state(ClaudeState::Working);
        assert_eq!(
            a.poll(Some(Target::Clock), t0),
            Poll::WriteNow(Target::Screen(0), ClaudeState::Working)
        );
        a.note_write(t0);
        // Mais PreToolUse com a tela já no slot 0: nada a gravar.
        a.on_state(ClaudeState::Working);
        assert_eq!(a.poll(Some(Target::Screen(0)), t0), Poll::Idle);
    }

    #[test]
    fn changes_inside_interval_collapse_to_the_last_one() {
        let t0 = Instant::now();
        let mut a = AutoSwitch::new(settings(10));
        a.note_write(t0);
        a.on_state(ClaudeState::Waiting);
        let s = Duration::from_secs(1);
        assert_eq!(
            a.poll(Some(Target::Screen(0)), t0 + s),
            Poll::WaitUntil(t0 + 10 * s)
        );
        assert_eq!(a.next_wake(t0 + s), Some(9 * s));
        a.on_state(ClaudeState::Idle);
        a.on_state(ClaudeState::Working);
        // Voltou para onde já estava: nenhuma gravação.
        assert_eq!(a.poll(Some(Target::Screen(0)), t0 + 11 * s), Poll::Idle);

        a.on_state(ClaudeState::Idle);
        assert_eq!(
            a.poll(Some(Target::Screen(0)), t0 + 11 * s),
            Poll::WriteNow(Target::Screen(1), ClaudeState::Idle)
        );
        assert_eq!(a.pending(), None);
    }

    #[test]
    fn keep_and_disabled_do_nothing() {
        let mut s = settings(0);
        s.waiting = ScreenChoice::Keep;
        let mut a = AutoSwitch::new(s.clone());
        a.on_state(ClaudeState::Working);
        a.on_state(ClaudeState::Waiting);
        assert_eq!(a.poll(Some(Target::Clock), Instant::now()), Poll::Idle);

        s.enabled = false;
        a.set_settings(s);
        assert_eq!(a.on_state(ClaudeState::Idle), None);
        assert_eq!(a.poll(Some(Target::Screen(0)), Instant::now()), Poll::Idle);
    }

    #[test]
    fn manual_choice_cancels_pending() {
        let t0 = Instant::now();
        let mut a = AutoSwitch::new(settings(30));
        a.note_write(t0);
        a.on_state(ClaudeState::Idle);
        a.choose_manually();
        assert_eq!(a.next_wake(t0), None);
        assert_eq!(
            a.poll(Some(Target::Screen(0)), t0 + Duration::from_secs(60)),
            Poll::Idle
        );
    }

    #[test]
    fn manual_choice_survives_repeated_states() {
        let t0 = Instant::now();
        let later = t0 + Duration::from_secs(60);
        let mut a = AutoSwitch::new(settings(10));
        a.on_state(ClaudeState::Working);
        a.choose_manually();
        a.note_write(t0);
        // PreToolUse/PostToolUse repetem "trabalhando": a escolha continua valendo.
        a.on_state(ClaudeState::Working);
        a.on_state(ClaudeState::Working);
        assert_eq!(a.poll(Some(Target::Screen(3)), later), Poll::Idle);
        // Mudou de estado: volta a trocar sozinho.
        a.on_state(ClaudeState::Idle);
        assert_eq!(
            a.poll(Some(Target::Screen(3)), later),
            Poll::WriteNow(Target::Screen(1), ClaudeState::Idle)
        );
        a.on_state(ClaudeState::Working);
        assert_eq!(
            a.poll(Some(Target::Screen(3)), later),
            Poll::WriteNow(Target::Screen(0), ClaudeState::Working)
        );
    }

    #[test]
    fn hold_delays_and_rechecks_after() {
        let t0 = Instant::now();
        let s = Duration::from_secs(1);
        let mut a = AutoSwitch::new(settings(10));
        a.note_write(t0);
        a.hold_until(t0 + 30 * s);
        a.on_state(ClaudeState::Working);
        // Mesmo já no slot 0, espera a pausa acabar (a tela pode mudar na mão até lá).
        assert_eq!(
            a.poll(Some(Target::Screen(0)), t0 + 11 * s),
            Poll::WaitUntil(t0 + 30 * s)
        );
        assert_eq!(a.next_wake(t0 + 20 * s), Some(10 * s));
        // O atalho mostrou o slot 1; depois da pausa volta para o estado atual.
        assert_eq!(
            a.poll(Some(Target::Screen(1)), t0 + 31 * s),
            Poll::WriteNow(Target::Screen(0), ClaudeState::Working)
        );
    }

    #[test]
    fn failed_switch_is_retried_after_the_interval_unless_a_newer_state_came() {
        let t0 = Instant::now();
        let mut a = AutoSwitch::new(settings(10));
        a.on_state(ClaudeState::Working);
        let Poll::WriteNow(target, state) = a.poll(None, t0) else {
            panic!("deveria trocar");
        };
        a.retry(target, state, t0);
        assert_eq!(
            a.poll(None, t0),
            Poll::WaitUntil(t0 + Duration::from_secs(10))
        );
        assert_eq!(
            a.poll(None, t0 + Duration::from_secs(10)),
            Poll::WriteNow(target, state)
        );
        a.on_state(ClaudeState::Idle);
        a.retry(target, state, t0);
        assert_eq!(a.pending().map(|p| p.1), Some(ClaudeState::Idle));
    }
}
