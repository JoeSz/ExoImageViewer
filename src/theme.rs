// Light, dark or like the system (setting `theme`).
// Windows and macOS: Slint's own style is switched (global Theme in ui/tr.slint). Linux: the colours come from Qt, and
// Slint has no function to change them, so a few lines of C++ talk to Qt (built like Slint's own Qt backend).

#[cfg(target_os = "linux")]
mod qt {
    use cpp::cpp;

    cpp! {{
        #include <QtGui/QPalette>
        #include <QtGui/QStyleHints>
        #include <QtWidgets/QApplication>
        #include <QtWidgets/QStyle>
        #include <QtWidgets/QStyleFactory>
        #include <cstring>
    }}

    /// The colours of KDE's Breeze: number of the role in Qt (QPalette::ColorRole), light, dark.
    const BREEZE: [[u32; 3]; 19] = [
        [0, 0x232629, 0xfcfcfc],  // WindowText
        [1, 0xfcfcfc, 0x292c30],  // Button
        [2, 0xffffff, 0x40464c],  // Light
        [3, 0xd8dadc, 0x33383c],  // Midlight
        [4, 0x888e93, 0x101112],  // Dark
        [5, 0xb9bcbe, 0x4c5257],  // Mid
        [6, 0x232629, 0xfcfcfc],  // Text
        [7, 0xffffff, 0xffffff],  // BrightText
        [8, 0x232629, 0xfcfcfc],  // ButtonText
        [9, 0xffffff, 0x141618],  // Base
        [10, 0xeff0f1, 0x202326], // Window
        [11, 0x000000, 0x000000], // Shadow
        [12, 0x3daee9, 0x3daee9], // Highlight
        [13, 0xffffff, 0xfcfcfc], // HighlightedText
        [14, 0x2980b9, 0x1d99f3], // Link
        [16, 0xf7f7f7, 0x1d1f22], // AlternateBase
        [18, 0xf7f7f7, 0x292c30], // ToolTipBase
        [19, 0x232629, 0xfcfcfc], // ToolTipText
        [20, 0x707d8a, 0xa1a9b1], // PlaceholderText
    ];
    /// Texts of things that cannot be used, light and dark.
    const DISABLED: [u32; 2] = [0xa0a3a6, 0x6e7175];

    /// The names of the styles that Qt finds on this system ("Breeze", "Fusion", "kvantum" …).
    pub fn looks() -> Vec<String> {
        let mut names = vec![0_u8; 4096];
        let (buffer, room) = (names.as_mut_ptr(), names.len());
        // SAFETY: writes at most `room` bytes into the buffer and says how many.
        let length = cpp!(unsafe [buffer as "char *", room as "size_t"] -> usize as "size_t" {
            const QByteArray all = QStyleFactory::keys().join('\n').toUtf8();
            const size_t length = qMin(room, size_t(all.size()));
            std::memcpy(buffer, all.constData(), length);
            return length;
        });
        names.truncate(length);
        String::from_utf8_lossy(&names).lines().map(str::to_string).collect()
    }

    /// "" = as the system. In the AppImage Qt does not know the wish of a KDE desktop: there Breeze, if it is in it.
    /// Sets the colours back, so `apply` has to follow.
    pub fn set_look(name: &str) {
        let kde = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|desktop| desktop.contains("KDE"));
        let (text, length) = (name.as_ptr(), name.len());
        // SAFETY: called on the UI thread like `apply`; the name is only read here.
        cpp!(unsafe [text as "const char *", length as "size_t", kde as "bool"] {
            if (!qApp) return;
            static const QString own = QApplication::style()->name();
            QString wanted = QString::fromUtf8(text, int(length));
            if (wanted.isEmpty()) {
                wanted = own;
                if (kde && own.compare(QLatin1String("fusion"), Qt::CaseInsensitive) == 0
                    && QStyleFactory::keys().contains(QLatin1String("Breeze"), Qt::CaseInsensitive))
                    wanted = QStringLiteral("Breeze");
            }
            if (QApplication::style()->name().compare(wanted, Qt::CaseInsensitive) == 0) return;
            // A style that is no longer installed: nothing changes.
            if (QStyle *style = QStyleFactory::create(wanted)) QApplication::setStyle(style);
        })
    }

    /// `choice`: 0 as the system, 1 light, 2 dark.
    pub fn apply(choice: i32) {
        let (roles, count) = (BREEZE.as_ptr().cast::<u32>(), BREEZE.len());
        let disabled = DISABLED.as_ptr();
        // SAFETY: called on the UI thread after the window was made, so the QApplication exists (checked anyway). The
        // two tables are read only here.
        cpp!(unsafe [choice as "int", roles as "const quint32 *", count as "size_t",
                     disabled as "const quint32 *"] {
            if (!qApp) return;
            // Back to the system's colours first, then the desktop is asked (Qt 6.8 and newer): so the window frame can
            // follow too, where it plays along.
            QApplication::setPalette(QPalette());
            #if QT_VERSION >= QT_VERSION_CHECK(6, 8, 0)
                QGuiApplication::styleHints()->setColorScheme(static_cast<Qt::ColorScheme>(choice));
            #endif
            const bool dark_now = QApplication::palette().color(QPalette::Window).lightness() < 128;
            if (choice == 0 || dark_now == (choice == 2)) return;
            // It did not (yet): our own colours.
            QPalette p;
            for (size_t i = 0; i < count; ++i)
                p.setColor(QPalette::All, static_cast<QPalette::ColorRole>(roles[3 * i]), QColor(QRgb(roles[3 * i + choice])));
            for (auto role : {QPalette::WindowText, QPalette::Text, QPalette::ButtonText})
                p.setColor(QPalette::Disabled, role, QColor(QRgb(disabled[choice - 1])));
            QApplication::setPalette(p);
        })
    }
}

#[cfg(target_os = "linux")]
pub use qt::{apply as apply_qt, looks, set_look};

#[cfg(not(target_os = "linux"))]
pub fn looks() -> Vec<String> {
    Vec::new()
}

#[cfg(not(target_os = "linux"))]
pub fn set_look(_name: &str) {}

#[cfg(not(target_os = "linux"))]
pub fn apply_qt(_choice: i32) {}
