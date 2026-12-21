// SPDX-License-Identifier: GPL-3.0-or-later
// The detail waveform as a scene-graph item (ADR 0012, qt6-rewrite-plan section 3). It owns no
// song data: updatePolish() (GUI thread) asks the Rust `WaveModel` to write this frame's
// vertices into a buffer the item reuses; updatePaintNode() (render thread, GUI blocked) only
// copies that buffer into two geometry nodes, a triangle strip for the bars and a line strip
// for single samples at deep zoom. Playhead and loop are plain QML items (`Waveform.qml`).
#pragma once

#include <QtCore/QPointer>
#include <QtGui/QColor>
#include <QtQml/qqmlregistration.h>
#include <QtQuick/QQuickItem>
#include <vector>

class WaveModel;

class WaveformItem : public QQuickItem
{
    Q_OBJECT
    QML_ELEMENT
    /// The `WaveModel` to draw (any other object draws nothing).
    Q_PROPERTY(QObject *model READ model WRITE setModel NOTIFY modelChanged)
    Q_PROPERTY(QColor color READ color WRITE setColor NOTIFY colorChanged)

public:
    explicit WaveformItem(QQuickItem *parent = nullptr);

    QObject *model() const;
    void setModel(QObject *model);
    QColor color() const { return m_color; }
    void setColor(const QColor &color);

signals:
    void modelChanged();
    void colorChanged();

protected:
    void updatePolish() override;
    QSGNode *updatePaintNode(QSGNode *old, UpdatePaintNodeData *) override;
    void geometryChange(const QRectF &newGeometry, const QRectF &oldGeometry) override;
    void itemChange(ItemChange change, const ItemChangeData &data) override;

private:
    QPointer<QObject> m_model;
    WaveModel *m_wave = nullptr;  // m_model as a WaveModel, null when not one
    QColor m_color = QColor(0x4a, 0x7f, 0xb5);
    bool m_colorDirty = true;
    std::vector<float> m_verts;  // x, y pairs; grows with the width only
    int m_count = 0;
    bool m_lines = false;
};
