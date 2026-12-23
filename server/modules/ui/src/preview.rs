use crate::model::{UiDesignDetail, UiSourceType};

fn escape_html(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn escape_script_json(raw: &str) -> String {
    raw.replace("</", "<\\/")
}

/// Renders a self-contained interactive preview & pin-annotation web page for a UI design.
pub fn render_preview_page(detail: &UiDesignDetail) -> String {
    let title = escape_html(&detail.design.title);
    let binding = match (
        detail.design.project_id.as_deref(),
        detail.design.target_unit_name.as_deref(),
    ) {
        (Some(p), Some(u)) => format!("{p} / {u}"),
        (Some(p), None) => p.to_string(),
        _ => "未绑定工程".to_string(),
    };
    let binding_html = escape_html(&binding);
    let payload_json = escape_script_json(
        &serde_json::to_string(detail).unwrap_or_else(|_| "{}".to_string()),
    );
    let source_label = match detail.design.source_type {
        UiSourceType::Prototype => "AI 交互原型",
        UiSourceType::ExternalLink => "外部设计链接",
        UiSourceType::Image => "设计截图",
    };

    format!(
        r#"<!doctype html>
<html lang="zh-CN">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>{title} · Codial UI 预览</title>
  <style>
    * {{ box-sizing: border-box; }}
    html, body {{ margin: 0; padding: 0; height: 100%; background: #0d1117; color: #e6edf3; font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif; }}
    body {{ display: flex; flex-direction: column; overflow: hidden; }}
    .topbar {{
      height: 48px; padding: 0 16px; display: flex; align-items: center; gap: 12px;
      background: #161b22; border-bottom: 1px solid #30363d; flex: none;
    }}
    .title {{ font-weight: 600; font-size: 14px; }}
    .badge {{
      font-size: 11px; padding: 2px 8px; border-radius: 999px;
      background: #21262d; border: 1px solid #30363d; color: #9ecbff;
    }}
    .spacer {{ flex: 1; }}
    .btn, select {{
      background: #21262d; color: #e6edf3; border: 1px solid #30363d; border-radius: 6px;
      padding: 5px 10px; font-size: 12px; cursor: pointer;
    }}
    .btn:hover {{ background: #30363d; }}
    .btn.active {{ background: #1f6feb; border-color: #388bfd; color: #fff; }}
    .main {{ flex: 1; display: flex; min-height: 0; }}
    .stage-wrap {{
      flex: 1; overflow: auto; display: flex; justify-content: center; align-items: flex-start;
      padding: 20px; background: radial-gradient(circle at 1px 1px, #21262d 1px, transparent 0) 0 0 / 20px 20px;
    }}
    .stage {{
      position: relative; background: #fff; border-radius: 10px; overflow: hidden;
      box-shadow: 0 12px 36px rgba(0,0,0,0.45); border: 1px solid #30363d;
      width: 100%; max-width: 1280px; min-height: 720px;
      transition: max-width 0.2s ease;
    }}
    .stage.tablet {{ max-width: 768px; }}
    .stage.mobile {{ max-width: 390px; }}
    .stage iframe {{ width: 100%; height: 760px; border: 0; display: block; background: #fff; }}
    .stage img {{ width: 100%; height: auto; display: block; }}
    .empty {{
      height: 520px; display: flex; flex-direction: column; align-items: center; justify-content: center;
      color: #8b949e; background: #161b22; gap: 10px; padding: 24px; text-align: center;
    }}
    .pin-layer {{
      position: absolute; inset: 0; pointer-events: none; z-index: 10;
    }}
    .pin-layer.annotating {{ pointer-events: auto; cursor: crosshair; background: rgba(31, 111, 235, 0.04); }}
    .pin-dot {{
      position: absolute; transform: translate(-50%, -50%);
      width: 24px; height: 24px; border-radius: 999px;
      background: #f85149; color: #fff; font-size: 11px; font-weight: 700;
      display: flex; align-items: center; justify-content: center;
      box-shadow: 0 2px 8px rgba(0,0,0,0.4); border: 2px solid #fff;
      pointer-events: auto; cursor: pointer;
    }}
    .pin-dot.resolved {{ background: #3fb950; opacity: 0.72; }}
    .sidebar {{
      width: 310px; background: #161b22; border-left: 1px solid #30363d;
      display: flex; flex-direction: column; min-height: 0;
    }}
    .side-head {{
      padding: 12px 14px; border-bottom: 1px solid #30363d; font-size: 13px; font-weight: 600;
      display: flex; align-items: center; justify-content: space-between;
    }}
    .pin-list {{ flex: 1; overflow: auto; padding: 10px; display: flex; flex-direction: column; gap: 8px; }}
    .pin-card {{
      background: #0d1117; border: 1px solid #30363d; border-radius: 8px; padding: 10px;
      font-size: 12px; display: flex; flex-direction: column; gap: 6px;
    }}
    .pin-card.resolved {{ opacity: 0.6; }}
    .pin-meta {{ display: flex; align-items: center; gap: 6px; color: #8b949e; font-size: 11px; }}
    .pin-actions {{ display: flex; gap: 6px; margin-top: 2px; }}
    .link-bar {{
      padding: 10px 14px; background: #0d1117; border-bottom: 1px solid #30363d;
      display: flex; align-items: center; justify-content: space-between; gap: 8px; font-size: 12px; color: #c9d1d9;
    }}
    a.ext-link {{ color: #58a6ff; text-decoration: none; }}
    a.ext-link:hover {{ text-decoration: underline; }}
  </style>
</head>
<body>
  <div class="topbar">
    <span class="title">{title}</span>
    <span class="badge">{source_label}</span>
    <span class="badge">{binding_html}</span>
    <select id="verSelect" title="切换版本"></select>
    <div class="spacer"></div>
    <button class="btn active" data-vp="desktop">Desktop</button>
    <button class="btn" data-vp="tablet">Tablet</button>
    <button class="btn" data-vp="mobile">Mobile</button>
    <button class="btn" id="pinToggle">✦ 批注模式</button>
  </div>
  <div class="main">
    <div class="stage-wrap">
      <div class="stage" id="stage">
        <div id="content"></div>
        <div class="pin-layer" id="pinLayer"></div>
      </div>
    </div>
    <aside class="sidebar">
      <div class="side-head">
        <span>画布批注 (<span id="pinCount">0</span>)</span>
        <span style="font-size:11px;color:#8b949e;font-weight:400;">开启批注模式后点击画面</span>
      </div>
      <div class="pin-list" id="pinList"></div>
    </aside>
  </div>
  <script>
    const DETAIL = {payload_json};
    const designId = DETAIL.design.id;
    let pins = DETAIL.pins || [];
    let annotating = false;

    const stage = document.getElementById('stage');
    const content = document.getElementById('content');
    const pinLayer = document.getElementById('pinLayer');
    const pinList = document.getElementById('pinList');
    const pinCount = document.getElementById('pinCount');
    const verSelect = document.getElementById('verSelect');
    const pinToggle = document.getElementById('pinToggle');

    // Version selector
    const revisions = DETAIL.revisions || [];
    if (revisions.length === 0) {{
      const opt = document.createElement('option');
      opt.textContent = '暂无版本';
      verSelect.appendChild(opt);
      verSelect.disabled = true;
    }} else {{
      const curVer = DETAIL.current ? DETAIL.current.version : DETAIL.design.currentRevision;
      for (const r of revisions) {{
        const opt = document.createElement('option');
        opt.value = String(r.version);
        opt.textContent = `v${{r.version}} · ${{r.note || r.createdBy}}`;
        if (r.version === curVer) opt.selected = true;
        verSelect.appendChild(opt);
      }}
      verSelect.addEventListener('change', () => {{
        const u = new URL(location.href);
        u.searchParams.set('version', verSelect.value);
        location.href = u.toString();
      }});
    }}

    // Viewport switch
    document.querySelectorAll('[data-vp]').forEach(btn => {{
      btn.addEventListener('click', () => {{
        document.querySelectorAll('[data-vp]').forEach(b => b.classList.remove('active'));
        btn.classList.add('active');
        stage.classList.remove('tablet', 'mobile');
        if (btn.dataset.vp !== 'desktop') stage.classList.add(btn.dataset.vp);
      }});
    }});

    // Render content
    const cur = DETAIL.current;
    if (!cur) {{
      content.innerHTML = `<div class="empty">
        <div style="font-size:15px;color:#e6edf3;">当前暂无设计版本</div>
        <div>可在桌面端点击「用 Agent 设计」，或在右侧直接调用 <code>codial_ui_save_revision</code> 生成交互原型，或挂载墨刀 / Figma 链接。</div>
      </div>`;
    }} else if (cur.html && cur.html.trim().length > 0) {{
      const iframe = document.createElement('iframe');
      iframe.setAttribute('sandbox', 'allow-scripts allow-forms allow-modals');
      iframe.srcdoc = cur.html;
      content.appendChild(iframe);
    }} else if (cur.imageDataUrl && cur.imageDataUrl.trim().length > 0) {{
      const img = document.createElement('img');
      img.src = cur.imageDataUrl;
      content.appendChild(img);
    }} else if (cur.externalUrl && cur.externalUrl.trim().length > 0) {{
      const bar = document.createElement('div');
      bar.className = 'link-bar';
      const urlSpan = document.createElement('span');
      urlSpan.textContent = '外部设计链接（如目标站点禁止 iframe 嵌入，请点右侧新窗口打开）：';
      const a = document.createElement('a');
      a.className = 'ext-link';
      a.href = cur.externalUrl;
      a.target = '_blank';
      a.rel = 'noopener noreferrer';
      a.textContent = '新窗口打开 ↗';
      bar.appendChild(urlSpan);
      bar.appendChild(a);
      content.appendChild(bar);
      const iframe = document.createElement('iframe');
      iframe.src = cur.externalUrl;
      content.appendChild(iframe);
    }} else {{
      content.innerHTML = `<div class="empty">当前版本暂无可预览内容</div>`;
    }}

    function renderPins() {{
      pinLayer.innerHTML = '';
      pinList.innerHTML = '';
      pinCount.textContent = String(pins.length);
      pins.forEach((p, idx) => {{
        const dot = document.createElement('div');
        dot.className = 'pin-dot' + (p.resolved ? ' resolved' : '');
        dot.style.left = p.x + '%';
        dot.style.top = p.y + '%';
        dot.textContent = String(idx + 1);
        dot.title = p.comment;
        pinLayer.appendChild(dot);

        const card = document.createElement('div');
        card.className = 'pin-card' + (p.resolved ? ' resolved' : '');
        const meta = document.createElement('div');
        meta.className = 'pin-meta';
        meta.textContent = `#${{idx + 1}} · v${{p.revision}} · (${{Math.round(p.x)}}%, ${{Math.round(p.y)}}%)`;
        const body = document.createElement('div');
        body.textContent = p.comment;
        const actions = document.createElement('div');
        actions.className = 'pin-actions';
        const toggleBtn = document.createElement('button');
        toggleBtn.className = 'btn';
        toggleBtn.textContent = p.resolved ? '重新打开' : '标记已解决';
        toggleBtn.onclick = async () => {{
          const res = await fetch(`/api/ui/designs/${{encodeURIComponent(designId)}}/pins/${{encodeURIComponent(p.id)}}`, {{
            method: 'PATCH',
            headers: {{ 'Content-Type': 'application/json' }},
            body: JSON.stringify({{ resolved: !p.resolved }}),
          }});
          if (res.ok) {{
            const updated = await res.json();
            pins = pins.map(item => item.id === p.id ? updated : item);
            renderPins();
          }}
        }};
        const delBtn = document.createElement('button');
        delBtn.className = 'btn';
        delBtn.textContent = '删除';
        delBtn.onclick = async () => {{
          const res = await fetch(`/api/ui/designs/${{encodeURIComponent(designId)}}/pins/${{encodeURIComponent(p.id)}}`, {{
            method: 'DELETE',
          }});
          if (res.ok) {{
            pins = pins.filter(item => item.id !== p.id);
            renderPins();
          }}
        }};
        actions.appendChild(toggleBtn);
        actions.appendChild(delBtn);
        card.appendChild(meta);
        card.appendChild(body);
        card.appendChild(actions);
        pinList.appendChild(card);
      }});
    }}

    pinToggle.addEventListener('click', () => {{
      annotating = !annotating;
      pinToggle.classList.toggle('active', annotating);
      pinLayer.classList.toggle('annotating', annotating);
    }});

    pinLayer.addEventListener('click', async (e) => {{
      if (!annotating || e.target !== pinLayer) return;
      const rect = pinLayer.getBoundingClientRect();
      const x = ((e.clientX - rect.left) / rect.width) * 100;
      const y = ((e.clientY - rect.top) / rect.height) * 100;
      const comment = window.prompt('输入该位置的 UI 修改批注：');
      if (!comment || !comment.trim()) return;
      const res = await fetch(`/api/ui/designs/${{encodeURIComponent(designId)}}/pins`, {{
        method: 'POST',
        headers: {{ 'Content-Type': 'application/json' }},
        body: JSON.stringify({{
          revision: DETAIL.current ? DETAIL.current.version : DETAIL.design.currentRevision,
          x,
          y,
          comment: comment.trim(),
        }}),
      }});
      if (res.ok) {{
        const created = await res.json();
        pins.push(created);
        renderPins();
      }}
    }});

    renderPins();
  </script>
</body>
</html>
"#
    )
}
