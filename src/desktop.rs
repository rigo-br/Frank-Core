//! Detecção independente do ambiente gráfico em que o Frank Core está rodando.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Desktop {
    Gnome,
    KdePlasma,
    Cinnamon,
    #[default]
    Other,
}

impl Desktop {
    pub fn detect() -> Self {
        Self::from_values(
            &std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(),
            &std::env::var("XDG_SESSION_DESKTOP").unwrap_or_default(),
            &std::env::var("DESKTOP_SESSION").unwrap_or_default(),
            std::env::var("KDE_FULL_SESSION")
                .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes"))
                .unwrap_or(false),
            std::env::var("CINNAMON_VERSION")
                .map(|v| !v.trim().is_empty())
                .unwrap_or(false),
        )
    }

    fn from_values(
        current: &str,
        session: &str,
        desktop_session: &str,
        kde: bool,
        cinnamon: bool,
    ) -> Self {
        // XDG_CURRENT_DESKTOP é a fonte primária. Só consultamos as fontes
        // seguintes quando a anterior não contém um identificador reconhecido.
        // Isso evita que variáveis residuais de outra sessão vençam por tipo.
        fn from_xdg(value: &str) -> Option<Desktop> {
            value
                .split([':', ';', ','])
                .map(str::trim)
                .filter(|token| !token.is_empty())
                .find_map(|token| match token.to_ascii_lowercase().as_str() {
                    "gnome" | "gnome-classic" | "gnome-xorg" => Some(Desktop::Gnome),
                    "kde" | "plasma" | "plasmawayland" => Some(Desktop::KdePlasma),
                    "cinnamon" | "x-cinnamon" => Some(Desktop::Cinnamon),
                    _ => None,
                })
        }

        if let Some(desktop) = from_xdg(current) {
            return desktop;
        }
        if let Some(desktop) = from_xdg(session) {
            return desktop;
        }
        if let Some(desktop) = from_xdg(desktop_session) {
            return desktop;
        }

        // Variáveis específicas são apenas fallback quando nenhum identificador
        // XDG reconhecido foi encontrado. Um conflito explícito permanece Other.
        match (kde, cinnamon) {
            (true, false) => Self::KdePlasma,
            (false, true) => Self::Cinnamon,
            _ => Self::Other,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Gnome => "GNOME",
            Self::KdePlasma => "KDE Plasma",
            Self::Cinnamon => "Cinnamon",
            Self::Other => "Not detected",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Desktop;

    #[test]
    fn detecta_desktops_por_variaveis_xdg() {
        assert_eq!(
            Desktop::from_values("GNOME", "", "", false, false),
            Desktop::Gnome
        );
        assert_eq!(
            Desktop::from_values("KDE", "", "", false, false),
            Desktop::KdePlasma
        );
        assert_eq!(
            Desktop::from_values("X-Cinnamon", "", "", false, false),
            Desktop::Cinnamon
        );
        assert_eq!(
            Desktop::from_values("GNOME:GNOME-Classic", "", "", false, false),
            Desktop::Gnome
        );
    }

    #[test]
    fn detecta_desktop_por_variaveis_especificas() {
        assert_eq!(
            Desktop::from_values("", "", "plasma", true, false),
            Desktop::KdePlasma
        );
        assert_eq!(
            Desktop::from_values("", "", "", false, true),
            Desktop::Cinnamon
        );
        assert_eq!(
            Desktop::from_values("sway", "", "", false, false),
            Desktop::Other
        );
    }

    #[test]
    fn nao_confunde_identificadores_por_substring_ou_flags_falsas() {
        assert_eq!(
            Desktop::from_values("not-gnome", "", "", false, false),
            Desktop::Other
        );
        assert_eq!(
            Desktop::from_values("plasma-like", "", "", false, false),
            Desktop::Other
        );
        assert_eq!(
            Desktop::from_values("cinnamon-session", "", "", false, false),
            Desktop::Other
        );
        assert_eq!(
            Desktop::from_values("", "", "", false, false),
            Desktop::Other
        );
    }

    #[test]
    fn respeita_precedencia_entre_variaveis_xdg() {
        assert_eq!(
            Desktop::from_values("GNOME", "KDE", "cinnamon", true, true),
            Desktop::Gnome
        );
        assert_eq!(
            Desktop::from_values("", "KDE", "cinnamon", false, true),
            Desktop::KdePlasma
        );
        assert_eq!(
            Desktop::from_values("sway", "KDE", "cinnamon", false, false),
            Desktop::KdePlasma
        );
    }

    #[test]
    fn flags_especificas_so_sao_fallback_sem_xdg_reconhecido() {
        assert_eq!(
            Desktop::from_values("", "", "", true, false),
            Desktop::KdePlasma
        );
        assert_eq!(Desktop::from_values("", "", "", true, true), Desktop::Other);
    }

    #[test]
    fn aceita_identificadores_de_sessao_conhecidos() {
        assert_eq!(
            Desktop::from_values("ubuntu:GNOME", "", "", false, false),
            Desktop::Gnome
        );
        assert_eq!(
            Desktop::from_values("plasmawayland", "", "", false, false),
            Desktop::KdePlasma
        );
        assert_eq!(
            Desktop::from_values("X-Cinnamon", "", "", false, false),
            Desktop::Cinnamon
        );
    }
}
