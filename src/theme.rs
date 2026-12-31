// Light, dark or like the system (setting `theme`).
// Windows and macOS: Slint's own style is switched (global Theme in ui/tr.slint). Linux: the colours come from Qt, and
// Slint has no function to change them, so a few lines of C++ talk to Qt (built like Slint's own Qt backend).

#[cfg(target_os = "linux")]
mod qt {
    use cpp::cpp;

    cpp! {{
        #include <QtGui/QPalette>
        #include <QtGui/QStyleHints>
        #include <QtGui/QWindow>
        #include <QtGui/QFont>
        #include <QtGui/QScreen>
        #include <QtGui/QCursor>
        #include <QtWidgets/QWidget>
        #include <QtWidgets/QApplication>
        #include <QtWidgets/QStyle>
        #include <QtWidgets/QStyleFactory>
        #include <QtWidgets/QGraphicsOpacityEffect>
        #include <QtCore/QEvent>
        #include <cstring>

        // Slint puts a menu where the mouse is, even if only its first lines have room there. Wayland moves it by itself.
        // A menu gets its real size only after it was shown, so the place that was asked for is remembered.
        static void exo_keep_on_screen(QWidget *menu, QEvent::Type why) {
            static bool moving = false;
            if (moving || QGuiApplication::platformName().startsWith(QLatin1String("wayland"))) return;
            if (why == QEvent::Show || (why == QEvent::Move && menu->pos() != menu->property("exo_put").toPoint())) {
                menu->setProperty("exo_wanted", menu->pos());
                menu->setProperty("exo_mouse", QCursor::pos());
            }
            QPoint at = menu->property("exo_wanted").toPoint();
            const QPoint mouse = menu->property("exo_mouse").toPoint();
            const QScreen *screen = QGuiApplication::screenAt(mouse);
            if (!screen) screen = menu->screen();
            // Some X11 desktops report no free area at all.
            QRect room = screen->availableGeometry();
            if (room.isEmpty()) room = screen->geometry();
            if (menu->width() > room.width() || menu->height() > room.height()) return;
            if (at.y() + menu->height() > room.bottom() + 1) {
                // Above the mouse where it fits, like the menus of other programs; otherwise as far down as possible.
                const bool at_mouse = (at - mouse).manhattanLength() <= 6;
                const int above = mouse.y() - menu->height();
                at.setY(at_mouse && above >= room.top() ? above : room.bottom() + 1 - menu->height());
            }
            at.setX(qMax(room.left(), qMin(at.x(), room.right() + 1 - menu->width())));
            at.setY(qMax(room.top(), at.y()));
            menu->setProperty("exo_put", at);
            if (at == menu->pos()) return;
            moving = true;
            menu->move(at);
            moving = false;
        }
    }}

    // A block of its own: the macro cannot take more at once.
    cpp! {{
        // Slint's menus are windows of their own. Those that open from now on let a little of what is behind them through,
        // and none of them ends below the screen.
        // Wayland: when the system does not answer to a frame within 100 ms, Qt takes the window for hidden. A redraw that
        // was asked for meanwhile stays "pending" when it is back, and Qt drops every later one because of it: nothing
        // that is switched shows until the window gets another size. QWidget::update() goes another way, and the frame
        // it draws frees the pending one.
        struct SeeThroughMenus : QObject {
            bool on = false;
            bool eventFilter(QObject *object, QEvent *event) override {
                const QEvent::Type why = event->type();
                if (why == QEvent::Expose && object->isWindowType() && static_cast<QWindow *>(object)->isExposed()
                    && QGuiApplication::platformName().startsWith(QLatin1String("wayland"))) {
                    const auto widgets = QApplication::topLevelWidgets();
                    for (QWidget *widget : widgets) {
                        if (widget->windowHandle() == object) widget->update();
                    }
                }
                if ((why == QEvent::Show || why == QEvent::Move || why == QEvent::Resize) && object->isWidgetType()) {
                    auto *widget = static_cast<QWidget *>(object);
                    if (widget->isWindow() && widget->isVisible() && widget->windowType() == Qt::Popup) exo_keep_on_screen(widget, why);
                }
                if (on && event->type() == QEvent::Show && object->isWidgetType()) {
                    auto *widget = static_cast<QWidget *>(object);
                    if (widget->isWindow() && widget->windowType() == Qt::Popup) {
                        const qreal part = 0.92;
                        // X11: the system does it, and where nothing can be seen through it stays as it was.
                        if (QGuiApplication::platformName() == QLatin1String("xcb")) {
                            widget->setWindowOpacity(part);
                        } else if (!widget->graphicsEffect()) {
                            auto *effect = new QGraphicsOpacityEffect(widget);
                            effect->setOpacity(part);
                            widget->setGraphicsEffect(effect);
                        }
                    }
                }
                return false;
            }
        };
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

    /// `choice`: 0 as the system, 1 light, 2 dark. True: the colours are dark now.
    pub fn apply(choice: i32) -> bool {
        let (roles, count) = (BREEZE.as_ptr().cast::<u32>(), BREEZE.len());
        let disabled = DISABLED.as_ptr();
        // SAFETY: called on the UI thread after the window was made, so the QApplication exists (checked anyway). The
        // two tables are read only here.
        cpp!(unsafe [choice as "int", roles as "const quint32 *", count as "size_t",
                     disabled as "const quint32 *"] -> bool as "bool" {
            if (!qApp) return false;
            // Back to the system's colours first, then the desktop is asked (Qt 6.8 and newer): so the window frame can
            // follow too, where it plays along.
            QApplication::setPalette(QPalette());
            #if QT_VERSION >= QT_VERSION_CHECK(6, 8, 0)
                QGuiApplication::styleHints()->setColorScheme(static_cast<Qt::ColorScheme>(choice));
            #endif
            const bool dark_now = QApplication::palette().color(QPalette::Window).lightness() < 128;
            if (choice == 0 || dark_now == (choice == 2)) return dark_now;
            // It did not (yet): our own colours.
            QPalette p;
            for (size_t i = 0; i < count; ++i)
                p.setColor(QPalette::All, static_cast<QPalette::ColorRole>(roles[3 * i]), QColor(QRgb(roles[3 * i + choice])));
            for (auto role : {QPalette::WindowText, QPalette::Text, QPalette::ButtonText})
                p.setColor(QPalette::Disabled, role, QColor(QRgb(disabled[choice - 1])));
            QApplication::setPalette(p);
            return choice == 2;
        })
    }

    /// The colours of a skin on top of those that `apply` has set: [role, colour] each.
    pub fn add_colors(roles: &[[u32; 2]], disabled: Option<u32>) {
        let (list, count) = (roles.as_ptr().cast::<u32>(), roles.len());
        let (grey, has_grey) = (disabled.unwrap_or_default(), disabled.is_some());
        // SAFETY: like `apply`.
        cpp!(unsafe [list as "const quint32 *", count as "size_t", grey as "quint32", has_grey as "bool"] {
            if (!qApp || (!count && !has_grey)) return;
            QPalette p = QApplication::palette();
            for (size_t i = 0; i < count; ++i)
                // (An older Qt does not have all of the roles.)
                if (list[2 * i] < quint32(QPalette::NColorRoles))
                    p.setColor(QPalette::All, static_cast<QPalette::ColorRole>(list[2 * i]), QColor(QRgb(list[2 * i + 1])));
            if (has_grey)
                for (auto role : {QPalette::WindowText, QPalette::Text, QPalette::ButtonText})
                    p.setColor(QPalette::Disabled, role, QColor(QRgb(grey)));
            QApplication::setPalette(p);
        })
    }

    /// `changed` is called when the desktop goes from light to dark, or back (Qt 6.5 and newer).
    pub fn on_system_change(changed: extern "C" fn()) {
        let call = changed as *const std::ffi::c_void;
        // SAFETY: called on the UI thread; the function lives as long as the program. (The macro cannot write the type
        // of a function, so its address goes over.)
        cpp!(unsafe [call as "const void *"] {
            if (!qApp) return;
            const auto changed = reinterpret_cast<void (*)()>(const_cast<void *>(call));
            #if QT_VERSION >= QT_VERSION_CHECK(6, 5, 0)
                QObject::connect(QGuiApplication::styleHints(), &QStyleHints::colorSchemeChanged, qApp, [changed] { changed(); });
            #endif
        })
    }

    /// Slint does not tell which window of Qt is which: gives every new one this name. (`window` is there so that it
    /// has been made.)
    pub fn name_window(_window: &slint::Window, name: &str) {
        let (text, length) = (name.as_ptr(), name.len());
        // SAFETY: called on the UI thread; the name is only read here.
        cpp!(unsafe [text as "const char *", length as "size_t"] {
            if (!qApp) return;
            const QString name = length ? QString::fromUtf8(text, int(length)) : QStringLiteral("other");
            for (QWidget *widget : QApplication::topLevelWidgets())
                // (Slint also has a hidden one for its buttons, which does not follow the mouse.)
                if (widget->objectName().isEmpty() && widget->hasMouseTracking()) widget->setObjectName(name);
        })
    }

    /// The main window in front of all others. `token`: the right to do so under Wayland, from the start that was made for it ("" =
    /// none). X11 needs nothing.
    pub fn to_the_front(token: &str) {
        let (text, length) = (token.as_ptr(), token.len());
        // SAFETY: called on the UI thread; the text is only read here.
        cpp!(unsafe [text as "const char *", length as "size_t"] {
            if (!qApp) return;
            // (Qt takes it from there, uses it once and forgets it.)
            if (length) qputenv("XDG_ACTIVATION_TOKEN", QByteArray(text, int(length)));
            for (QWidget *widget : QApplication::topLevelWidgets()) {
                if (widget->objectName() != QLatin1String("main") || !widget->isVisible()) continue;
                widget->raise();
                widget->activateWindow();
            }
        })
    }

    /// The fields, lists and ticks of the desktop's style get letters of this size, too.
    pub fn set_letters(size: i32) {
        // SAFETY: called on the UI thread.
        cpp!(unsafe [size as "int"] {
            if (!qApp) return;
            QFont font = QApplication::font();
            if (font.pixelSize() == size) return;
            font.setPixelSize(size);
            QApplication::setFont(font);
        })
    }

    /// Menus that let a little of what is behind them through.
    pub fn see_through_menus(on: bool) {
        // SAFETY: called on the UI thread; the filter lives as long as the program.
        cpp!(unsafe [on as "bool"] {
            if (!qApp) return;
            static SeeThroughMenus *filter = nullptr;
            if (!filter) {
                filter = new SeeThroughMenus;
                filter->setParent(qApp);
                qApp->installEventFilter(filter);
            }
            filter->on = on;
        })
    }

    /// Pixels of the screen per logical pixel for the main window; None without Qt.
    pub fn pixel_ratio() -> Option<f64> {
        // SAFETY: called on the UI thread, only reads.
        let ratio = cpp!(unsafe [] -> f64 as "double" {
            if (!qApp) return 0.0;
            for (QWidget *widget : QApplication::topLevelWidgets())
                if (widget->objectName() == QLatin1String("main")) return widget->devicePixelRatioF();
            return 0.0;
        });
        (ratio > 0.0).then_some(ratio)
    }

    /// The window `name`, which is already shown, stays in front of `below`; both can be used. Wayland has no "always
    /// on top", but a window that belongs to another one is always kept above it.
    pub fn keep_above(name: &str, below: &str) {
        let (text, length) = (name.as_ptr(), name.len());
        let (text2, length2) = (below.as_ptr(), below.len());
        // SAFETY: like `name_window`.
        cpp!(unsafe [text as "const char *", length as "size_t", text2 as "const char *", length2 as "size_t"] {
            if (!qApp) return;
            QWidget *above = nullptr, *below = nullptr;
            for (QWidget *widget : QApplication::topLevelWidgets()) {
                if (widget->objectName() == QString::fromUtf8(text, int(length))) above = widget;
                if (widget->objectName() == QString::fromUtf8(text2, int(length2))) below = widget;
            }
            if (!above || !below || !above->windowHandle() || !below->windowHandle()) return;
            if (above->windowHandle()->transientParent() == below->windowHandle()) return;
            // It only counts when the window appears.
            above->hide();
            above->windowHandle()->setTransientParent(below->windowHandle());
            above->show();
        })
    }
}

#[cfg(target_os = "linux")]
pub use qt::{
    add_colors, apply as apply_qt, keep_above, looks, name_window, on_system_change, pixel_ratio,
    see_through_menus, set_letters, set_look, to_the_front,
};

/// (There src/screen.rs does it.)
#[cfg(not(target_os = "linux"))]
pub fn to_the_front(_token: &str) {}

#[cfg(not(target_os = "linux"))]
pub fn looks() -> Vec<String> {
    Vec::new()
}

#[cfg(not(target_os = "linux"))]
pub fn set_look(_name: &str) {}

/// (There they follow the window.)
#[cfg(not(target_os = "linux"))]
pub fn set_letters(_size: i32) {}

#[cfg(not(target_os = "linux"))]
pub fn see_through_menus(_on: bool) {}

#[cfg(not(target_os = "linux"))]
pub fn apply_qt(_choice: i32) -> bool {
    false
}

#[cfg(not(target_os = "linux"))]
pub fn add_colors(_roles: &[[u32; 2]], _disabled: Option<u32>) {}

/// (There Slint tells it, see `system-colors-changed` in ui/main.slint.)
#[cfg(not(target_os = "linux"))]
pub fn on_system_change(_changed: extern "C" fn()) {}

#[cfg(not(target_os = "linux"))]
pub fn name_window(_window: &slint::Window, _name: &str) {}

/// (There the window is "always on top" by itself.)
#[cfg(not(target_os = "linux"))]
pub fn keep_above(_name: &str, _below: &str) {}
