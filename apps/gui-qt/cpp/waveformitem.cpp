// SPDX-License-Identifier: GPL-3.0-or-later
#include "lento-gui-qt/waveformitem.h"

#include "lento-gui-qt/src/wave.cxxqt.h"

#include <QtQuick/QQuickWindow>
#include <QtQuick/QSGFlatColorMaterial>
#include <QtQuick/QSGGeometryNode>
#include <algorithm>
#include <cmath>
#include <cstring>

WaveformItem::WaveformItem(QQuickItem *parent) : QQuickItem(parent)
{
    setFlag(ItemHasContents, true);
}

QObject *WaveformItem::model() const { return m_model; }

void WaveformItem::setModel(QObject *model)
{
    if (model == m_model)
        return;
    if (m_model)
        disconnect(m_model, nullptr, this, nullptr);
    m_model = model;
    m_wave = qobject_cast<WaveModel *>(model);
    if (m_wave) {
        connect(m_wave, &WaveModel::redraw, this, &QQuickItem::polish);
        connect(m_wave, &QObject::destroyed, this, [this] { m_wave = nullptr; });
    }
    emit modelChanged();
    polish();
}

void WaveformItem::setColor(const QColor &color)
{
    if (color == m_color)
        return;
    m_color = color;
    m_colorDirty = true;
    emit colorChanged();
    update();
}

void WaveformItem::geometryChange(const QRectF &n, const QRectF &o)
{
    QQuickItem::geometryChange(n, o);
    polish();
}

void WaveformItem::itemChange(ItemChange change, const ItemChangeData &data)
{
    QQuickItem::itemChange(change, data);
    if (change == ItemDevicePixelRatioHasChanged || change == ItemSceneChange)
        polish();
}

void WaveformItem::updatePolish()
{
    m_count = 0;
    if (m_wave && width() > 0 && height() > 0) {
        const double dpr = window() ? window()->effectiveDevicePixelRatio() : 1.0;
        // One column per physical pixel: 2 vertices (4 floats) each; the line strip needs
        // columns + 2 vertices. Grows only when the item gets wider.
        const size_t cols = size_t(std::max(0L, std::lround(width() * dpr)));
        const size_t need = cols * 4 + 8;
        if (m_verts.size() < need)
            m_verts.resize(need);
        const WaveFill f = m_wave->fill(height(), dpr, rust::Slice<float>(m_verts.data(), need));
        m_count = int(std::min<size_t>(f.vertices, need / 2));
        m_lines = f.lines;
    }
    update();
}

namespace {
QSGGeometryNode *makeNode(QSGGeometry::DrawingMode mode)
{
    auto *n = new QSGGeometryNode;
    auto *g = new QSGGeometry(QSGGeometry::defaultAttributes_Point2D(), 0);
    g->setDrawingMode(mode);
    g->setVertexDataPattern(QSGGeometry::StreamPattern);
    n->setGeometry(g);
    n->setFlag(QSGNode::OwnsGeometry);
    n->setMaterial(new QSGFlatColorMaterial);
    n->setFlag(QSGNode::OwnsMaterial);
    return n;
}

// Copies `count` vertices into `n`; reallocates only when the count changes (the width, or
// a switch between bars and samples).
void copyInto(QSGGeometryNode *n, const float *src, int count)
{
    QSGGeometry *g = n->geometry();
    if (g->vertexCount() != count)
        g->allocate(count);
    if (count > 0)
        std::memcpy(g->vertexDataAsPoint2D(), src, size_t(count) * 2 * sizeof(float));
    n->markDirty(QSGNode::DirtyGeometry);
}
}  // namespace

QSGNode *WaveformItem::updatePaintNode(QSGNode *old, UpdatePaintNodeData *)
{
    QSGNode *root = old;
    if (!root) {
        root = new QSGNode;
        root->appendChildNode(makeNode(QSGGeometry::DrawTriangleStrip));
        root->appendChildNode(makeNode(QSGGeometry::DrawLineStrip));
        m_colorDirty = true;
    }
    auto *bars = static_cast<QSGGeometryNode *>(root->firstChild());
    auto *lines = static_cast<QSGGeometryNode *>(bars->nextSibling());
    copyInto(bars, m_verts.data(), m_lines ? 0 : m_count);
    copyInto(lines, m_verts.data(), m_lines ? m_count : 0);
    if (m_colorDirty) {
        for (auto *n : {bars, lines}) {
            static_cast<QSGFlatColorMaterial *>(n->material())->setColor(m_color);
            n->markDirty(QSGNode::DirtyMaterial);
        }
        m_colorDirty = false;
    }
    return root;
}
