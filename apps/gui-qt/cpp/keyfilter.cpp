// SPDX-License-Identifier: GPL-3.0-or-later
// The window-level key filter (SPEC-GUI-020, Q6). It sees a key press before the window
// delivers it. A focused text field (anything that accepts input-method input) keeps its keys;
// else `PlayerModel::handleKey(key, modifiers, text)` decides. An empty answer means "not
// bound" and the event goes on; "act" means a player action ran; any other answer is the name
// of a window-level action, sent to the child object named `lentoHelp` (`toggle()`) for "help".
#include <QtCore/QCoreApplication>
#include <QtCore/QMetaObject>
#include <QtCore/QObject>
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

bool textFieldFocused()
{
    QObject *fo = QGuiApplication::focusObject();
    if (!fo)
        return false;
    QInputMethodQueryEvent q(Qt::ImEnabled);
    QCoreApplication::sendEvent(fo, &q);
    return q.value(Qt::ImEnabled).toBool();
}

class KeyFilter : public QObject
{
public:
    bool eventFilter(QObject *obj, QEvent *ev) override
    {
        if (ev->type() != QEvent::KeyPress)
            return false;
        auto *win = qobject_cast<QQuickWindow *>(obj);
        if (!win || textFieldFocused())
            return false;
        QObject *model = findModel(win);
        if (!model)
            return false;
        auto *ke = static_cast<QKeyEvent *>(ev);
        QString answer;
        const bool called = QMetaObject::invokeMethod(
            model, "handleKey", Qt::DirectConnection, Q_RETURN_ARG(QString, answer),
            Q_ARG(int, ke->key()), Q_ARG(int, int(ke->modifiers())), Q_ARG(QString, ke->text()));
        if (!called || answer.isEmpty())
            return false;
        if (answer == QLatin1String("help")) {
            if (QObject *help = findNamed(win, QStringLiteral("lentoHelp")))
                QMetaObject::invokeMethod(help, "toggle");
        }
        return true;
    }
};

} // namespace

extern "C" void lento_install_key_filter()
{
    static bool installed = false;
    QCoreApplication *app = QCoreApplication::instance();
    if (installed || !app)
        return;
    installed = true;
    app->installEventFilter(new KeyFilter); // lives as long as the application
}
