// SPDX-License-Identifier: GPL-3.0-or-later
// The window-level key filter (SPEC-GUI-020, Q6). It sees a key press before the window
// delivers it. A focused text field (anything that accepts input-method input) keeps its keys;
// else `PlayerModel::handleKey(key, modifiers, text)` decides. An empty answer means "not
// bound" and the event goes on; "act" means a player action ran; any other answer is the name
// of a window-level action: "help" calls `toggle()` on the object named `lentoHelp`, "open" calls
// `trigger("open")` on `lentoActions` (Q11/Q12; the shell opens the file dialog); "save" (Q20) too.
#include <QtCore/QCoreApplication>
#include <QtCore/QMetaObject>
#include <QtCore/QObject>
#include <QtCore/QVariant>
#include <QtGui/QGuiApplication>
#include <QtGui/QInputMethodQueryEvent>
#include <QtGui/QKeyEvent>
#include <QtQuick/QQuickItem>
#include <QtQuick/QQuickWindow>

namespace {

// The window's QML objects: its own children and those of its content item.
QList<QObject *> objectsOf(QQuickWindow *w)
{
    QList<QObject *> all = w->findChildren<QObject *>();
    if (QQuickItem *c = w->contentItem())
        all += c->findChildren<QObject *>();
    return all;
}

QObject *findModel(QQuickWindow *w)
{
    for (QObject *o : objectsOf(w))
        if (qstrcmp(o->metaObject()->className(), "PlayerModel") == 0)
            return o;
    return nullptr;
}

QObject *findNamed(QQuickWindow *w, const QString &name)
{
    for (QObject *o : objectsOf(w))
        if (o->objectName() == name)
            return o;
    return nullptr;
}

// The focus checks ask the window that got the key, not `QGuiApplication::focusObject()`: that
// is null until the window is the application's focus window, and a key arriving then would be
// taken for a player action although an item in the window owns it.
bool textFieldFocused(QQuickWindow *win)
{
    QObject *fo = win->activeFocusItem();
    if (!fo)
        return false;
    QInputMethodQueryEvent q(Qt::ImEnabled);
    QCoreApplication::sendEvent(fo, &q);
    return q.value(Qt::ImEnabled).toBool();
}

// Whether the focused item sits in an open popup (Dialog, Menu, ComboBox list): there Tab, the
// arrows, Space and Enter are for focus navigation, so only the help key is ours.
bool focusInPopup(QQuickWindow *win)
{
    QQuickItem *item = win->activeFocusItem();
    for (; item; item = item->parentItem())
        if (item->inherits("QQuickPopupItem"))
            return true;
    return false;
}

// Whether the focused item (QML property `ownsKeys: true`, e.g. a panel's resize edge) wants the
// keys itself: the window-level actions stay out of its way.
bool focusOwnsKeys(QQuickWindow *win)
{
    QQuickItem *item = win->activeFocusItem();
    return item && item->property("ownsKeys").toBool();
}

class KeyFilter : public QObject
{
public:
    explicit KeyFilter(QObject *parent) : QObject(parent)
    {
        setObjectName(QStringLiteral("lentoKeyFilter"));
    }
    bool eventFilter(QObject *obj, QEvent *ev) override
    {
        if (ev->type() != QEvent::KeyPress)
            return false;
        auto *win = qobject_cast<QQuickWindow *>(obj);
        if (!win || textFieldFocused(win))
            return false;
        QObject *model = findModel(win);
        if (!model)
            return false;
        auto *ke = static_cast<QKeyEvent *>(ev);
        if ((focusInPopup(win) || focusOwnsKeys(win)) && ke->key() != Qt::Key_Question)
            return false;
        QString answer;
        const bool called = QMetaObject::invokeMethod(
            model, "handleKey", Qt::DirectConnection, Q_RETURN_ARG(QString, answer),
            Q_ARG(int, ke->key()), Q_ARG(int, int(ke->modifiers())), Q_ARG(QString, ke->text()), Q_ARG(bool, ke->isAutoRepeat()));
        if (!called || answer.isEmpty())
            return false;
        if (answer == QLatin1String("act"))
            return true;
        // Only the window actions something handles consume the key; the rest (Esc closing a
        // popup, ...) go on to the focused item.
        if (answer == QLatin1String("help")) {
            if (QObject *help = findNamed(win, QStringLiteral("lentoHelp"))) {
                if (!ke->isAutoRepeat())
                    QMetaObject::invokeMethod(help, "toggle");
                return true;
            }
        }
        // Q11: the window actions that open a dialog or a page go through `lentoActions`; Shell
        // owns the file dialog (Q12) and stage mode (Q13) and gets those names from it.
        if (answer == QLatin1String("settings") || answer == QLatin1String("export")
            || answer == QLatin1String("open") || answer == QLatin1String("save")
            || answer == QLatin1String("toggleSidebar") || answer == QLatin1String("toggleDrawer")
            || answer == QLatin1String("toggleStage")
            || answer == QLatin1String("leaveStage")) {
            if (QObject *actions = findNamed(win, QStringLiteral("lentoActions"))) {
                // Esc only belongs to the stage shortcut while this window is actually staged.
                // Otherwise leave it to the focused item (Q13 follow-up).
                if (answer == QLatin1String("leaveStage")) {
                    QObject *shell = findNamed(win, QStringLiteral("lentoShell"));
                    if (!shell || !shell->property("stageMode").toBool())
                        return false;
                }
                if (!ke->isAutoRepeat())
                    QMetaObject::invokeMethod(actions, "trigger", Q_ARG(QVariant, QVariant(answer)));
                return true;
            }
        }
        return false;
    }
};

} // namespace

extern "C" void lento_install_key_filter()
{
    QCoreApplication *app = QCoreApplication::instance();
    if (!app || app->findChild<QObject *>(QStringLiteral("lentoKeyFilter"), Qt::FindDirectChildrenOnly))
        return;
    app->installEventFilter(new KeyFilter(app)); // owned by (and dies with) the application
}
