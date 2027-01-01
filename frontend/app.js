(function () {
  'use strict';

  var tauri = window.__TAURI__;
  var invoke = tauri.core.invoke;
  var listen = tauri.event.listen;
  var Channel = tauri.core.Channel;
  var appWindow = tauri.window.getCurrentWindow();
  var toPhysicalRects = window.WallyGeometry.toPhysicalRects;
  var scrollbarStripRect = window.WallyGeometry.scrollbarStripRect;
  var layout = window.WallyLayout;
  var P = window.WallyProtocol;

  var frame = document.getElementById('frame');
  var topbar = document.getElementById('topbar');
  var dragRow = document.getElementById('drag-row');
  var tabPhoneBtn = document.getElementById('tab-phone');
  var tabAiBtn = document.getElementById('tab-ai');
  var panicBtn = document.getElementById('panic-btn');
  var lookToggleBtn = document.getElementById('look-toggle-btn');
  var displayMenuBtn = document.getElementById('display-menu-btn');
  var collapseBtn = document.getElementById('collapse-btn');
  var settingsBtn = document.getElementById('settings-btn');
  var hideBtn = document.getElementById('hide-btn');
  var displayPanel = document.getElementById('display-panel');
  var modeSeethroughBtn = document.getElementById('mode-seethrough');
  var modeSolidBtn = document.getElementById('mode-solid');
  var opacitySlider = document.getElementById('opacity-slider');
  var opacityVal = document.getElementById('opacity-val');
  var opacityHint = document.getElementById('opacity-hint');
  var phoneOpacitySlider = document.getElementById('phone-opacity-slider');
  var phoneOpacityVal = document.getElementById('phone-opacity-val');
  var textSizeSlider = document.getElementById('text-size-slider');
  var textSizeVal = document.getElementById('text-size-val');
  var sideLeftBtn = document.getElementById('side-left');
  var sideRightBtn = document.getElementById('side-right');
  var sidebarHandle = document.getElementById('sidebar-handle');
  var handleChev = document.getElementById('handle-chev');
  var sidebar = document.getElementById('sidebar');
  var aiPane = document.getElementById('ai-pane');
  var phonePane = document.getElementById('phone-pane');
  var phoneDot = document.getElementById('phone-dot');
  var phoneStatusText = document.getElementById('phone-status-text');
  var phoneControlPill = document.getElementById('phone-control-pill');
  var phoneDeviceBar = document.getElementById('phone-device-bar');
  var phoneStage = document.getElementById('phone-stage');
  var phoneCanvas = document.getElementById('phone-canvas');
  var phoneEmptyLabel = document.getElementById('phone-empty-label');
  var questionInput = document.getElementById('question-input');
  var sendBtn = document.getElementById('send-btn');
  var protectWarning = document.getElementById('protect-warning');
  var noticeBox = document.getElementById('notice-box');
  var hotkeyWarning = document.getElementById('hotkey-warning');
  var aiError = document.getElementById('ai-error');
  var streamingCard = document.getElementById('streaming-card');
  var streamingStage = document.getElementById('streaming-stage');
  var streamingLabel = document.getElementById('streaming-label');
  var streamingBody = document.getElementById('streaming-body');
  var showHistoryBtn = document.getElementById('show-history-btn');
  var historyScroll = document.getElementById('history-scroll');
  var pill = document.getElementById('pill');
  var pillTab = document.getElementById('pill-tab');
  var meetingBadge = document.getElementById('meeting-badge');
  var meetingDot = document.getElementById('meeting-dot');
  var meetingLabel = document.getElementById('meeting-label');
  var pillMeetingBadge = document.getElementById('pill-meeting-badge');
  var pillMeetingDot = document.getElementById('pill-meeting-dot');
  var pillMeetingLabel = document.getElementById('pill-meeting-label');
  var expandBtn = document.getElementById('expand-btn');
  var pillPanicBtn = document.getElementById('pill-panic-btn');

  // Crisp inline SVG icons (zero external network requests)
  var ICONS = {
    meeting: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"><rect x="6" y="2" width="4" height="7.5" rx="2"/><path d="M3.5 7.5a4.5 4.5 0 0 0 9 0M8 12v2.2"/></svg>',
    listen: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"><path d="M2 8h2l1.6-4L8 12l2-6 1.5 2H14"/></svg>',
    see: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"><rect x="2" y="2.8" width="12" height="8.2" rx="1.5"/><path d="M5.5 13.2h5"/></svg>',
    seePhone: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6"><rect x="4.5" y="1.8" width="7" height="12.4" rx="1.6"/><circle cx="8" cy="11.8" r="0.6" fill="currentColor"/></svg>',
    retry: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M13 8a5 5 0 1 1-1.5-3.6L13 6"/><path d="M13 2.8V6H9.8"/></svg>',
    cancel: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M4 4l8 8M12 4l-8 8"/></svg>',
    clearHistory: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"><path d="M3 4.2h10M6 4.2V2.6h4v1.6M4.8 4.2l.7 9.2h5l.7-9.2"/></svg>',
    newTopic: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"><path d="M8 3v10M3 8h10"/></svg>',
    startStop: '<svg viewBox="0 0 16 16" fill="currentColor"><polygon points="5,3.2 12.5,8 5,12.8"/></svg>',
    stop: '<svg viewBox="0 0 16 16" fill="currentColor"><rect x="4" y="4" width="8" height="8" rx="1.5"/></svg>',
    freeze: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"><path d="M8 2v12M2 8h12M3.8 3.8l8.4 8.4M12.2 3.8l-8.4 8.4"/></svg>',
    scrollUp: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M4 10l4-4 4 4"/></svg>',
    scrollDown: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M4 6l4 4 4-4"/></svg>',
    scrollLeft: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M10 4L6 8l4 4"/></svg>',
    scrollRight: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M6 4l4 4-4 4"/></svg>',
    controlPhone: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M8 2.5a2.5 2.5 0 0 1 2.5 2.5v2M8 5.2v8M5.8 7.5a2.2 2.2 0 1 1 4.4 0"/></svg>',
    fastClear: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M9 1.8L3.8 9H8l-1 5.2L12.2 7H8l1-5.2z"/></svg>'
  };

  var settings = {
    activeTab: 'ai',
    look: { mode: 'seethrough', opacityPercent: 72, textSizePercent: 100, topBarAutoHide: true },
    sideBar: { side: 'right', autoHide: true, aiButtons: [], phoneButtons: [] },
    phone: {
      preferredSerial: null,
      qualityMode: 'balanced',
      pictureOpacity: 92,
      autoInvert: true,
      darkCutoff: 18,
      backingPercent: 35,
      trimTop: 0,
      trimBottom: 0,
      trimLeft: 0,
      trimRight: 0
    }
  };
  var aiState = {
    busy: false,
    stage: 'idle',
    streamingText: '',
    streamingLabel: '',
    error: null,
    history: [],
    historyCollapsed: false,
    canRetry: false,
    followUpCount: 0
  };
  var meetingStatus = { state: 'off', bufferSec: 0, bufferCapSec: 45, level: 0 };
  var phoneStatus = {
    state: 'disconnected',
    message: 'Ready',
    deviceName: '',
    devices: [],
    running: false,
    frozen: false,
    controlOn: false,
    qualityMode: 'balanced',
    videoSize: [0, 0],
    streamGen: 0
  };
  var phoneRunning = false;
  var phoneActiveGen = -1;
  var phoneDecodeGen = -1;
  var phoneDecoder = null;
  var phoneCodec = 'avc1.42E01F';
  var phoneSpsPps = null;
  var phoneNeedsKey = true;
  var phonePendingFrame = null;
  var phonePendingGen = -1;
  var phoneFrameHolder = P.createLatestFrameHolder();
  var phoneFrozenFrame = null;
  var phoneHasFrame = false;
  var seePhoneInFlight = false;
  var phoneTouchActive = false;
  var phoneLastTouchMoveMs = 0;
  var phoneLastFrameSize = { w: 0, h: 0 };
  var phoneRafScheduled = false;
  var phoneAutoInverted = false;
  var phoneFlipCandidateSince = 0;
  var phoneLastLumaSampleMs = 0;
  var lastRenderedSidebarKey = '';
  var lastRenderedDevicesKey = '';
  var lastRenderedHistoryKey = '';
  var sidebarButtonEls = {};
  var phoneProbeCanvas = document.createElement('canvas');
  phoneProbeCanvas.width = 16;
  phoneProbeCanvas.height = 16;
  var phoneProbeCtx = phoneProbeCanvas.getContext('2d', { willReadFrequently: true });
  var phoneGl = phoneCanvas.getContext('webgl2', {
    alpha: true,
    antialias: false,
    desynchronized: true,
    powerPreference: 'high-performance'
  });
  var phoneGlTex = null;
  var uSeeThrough = null;
  var uCutoff = null;
  var uBacking = null;
  var uInvert = null;
  var uCrop = null;

  (function initPhoneGL() {
    if (!phoneGl) return;
    var vsSrc =
      'attribute vec2 a_pos; varying vec2 v_uv;' +
      'void main(){ v_uv = vec2(a_pos.x*0.5+0.5, 0.5-a_pos.y*0.5); gl_Position = vec4(a_pos,0.0,1.0); }';
    var fsSrc =
      'precision mediump float;' +
      'varying vec2 v_uv;' +
      'uniform sampler2D u_tex;' +
      'uniform float u_see_through;' +
      'uniform float u_cutoff;' +
      'uniform float u_backing;' +
      'uniform float u_invert;' +
      'uniform vec4 u_crop;' +
      'void main(){' +
      '  vec2 uv = vec2(mix(u_crop.x, 1.0 - u_crop.z, v_uv.x), mix(u_crop.y, 1.0 - u_crop.w, v_uv.y));' +
      '  vec3 col = texture2D(u_tex, uv).rgb;' +
      '  if (u_invert > 0.5) { col = 1.0 - col; }' +
      '  if (u_see_through > 0.5) {' +
      '    float luma = dot(col, vec3(0.299, 0.587, 0.114));' +
      '    float a = smoothstep(u_cutoff * 0.65, u_cutoff + 0.08, luma);' +
      '    float out_a = clamp(a + (1.0 - a) * u_backing, 0.0, 1.0);' +
      '    vec3 out_rgb = mix(vec3(0.05, 0.06, 0.08), col, a);' +
      '    gl_FragColor = vec4(out_rgb * out_a, out_a);' +
      '  } else {' +
      '    gl_FragColor = vec4(col, 1.0);' +
      '  }' +
      '}';
    function compile(type, src) {
      var s = phoneGl.createShader(type);
      phoneGl.shaderSource(s, src);
      phoneGl.compileShader(s);
      return s;
    }
    var prog = phoneGl.createProgram();
    phoneGl.attachShader(prog, compile(phoneGl.VERTEX_SHADER, vsSrc));
    phoneGl.attachShader(prog, compile(phoneGl.FRAGMENT_SHADER, fsSrc));
    phoneGl.linkProgram(prog);
    phoneGl.useProgram(prog);

    uSeeThrough = phoneGl.getUniformLocation(prog, 'u_see_through');
    uCutoff = phoneGl.getUniformLocation(prog, 'u_cutoff');
    uBacking = phoneGl.getUniformLocation(prog, 'u_backing');
    uInvert = phoneGl.getUniformLocation(prog, 'u_invert');
    uCrop = phoneGl.getUniformLocation(prog, 'u_crop');

    var buf = phoneGl.createBuffer();
    phoneGl.bindBuffer(phoneGl.ARRAY_BUFFER, buf);
    phoneGl.bufferData(phoneGl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), phoneGl.STATIC_DRAW);
    var loc = phoneGl.getAttribLocation(prog, 'a_pos');
    phoneGl.enableVertexAttribArray(loc);
    phoneGl.vertexAttribPointer(loc, 2, phoneGl.FLOAT, false, 0, 0);

    phoneGlTex = phoneGl.createTexture();
    phoneGl.bindTexture(phoneGl.TEXTURE_2D, phoneGlTex);
    phoneGl.texParameteri(phoneGl.TEXTURE_2D, phoneGl.TEXTURE_WRAP_S, phoneGl.CLAMP_TO_EDGE);
    phoneGl.texParameteri(phoneGl.TEXTURE_2D, phoneGl.TEXTURE_WRAP_T, phoneGl.CLAMP_TO_EDGE);
    phoneGl.texParameteri(phoneGl.TEXTURE_2D, phoneGl.TEXTURE_MIN_FILTER, phoneGl.LINEAR);
    phoneGl.texParameteri(phoneGl.TEXTURE_2D, phoneGl.TEXTURE_MAG_FILTER, phoneGl.LINEAR);
  })();

  function syncFrameRef() {
    var cur = phoneFrameHolder.get();
    phoneFrozenFrame = cur.frame;
    phoneHasFrame = cur.hasFrame;
  }

  function closeFrozenFrame() {
    phoneFrameHolder.clear();
    syncFrameRef();
  }

  function clearPhoneCanvas() {
    if (phonePendingFrame) {
      try {
        phonePendingFrame.close();
      } catch (e) {}
      phonePendingFrame = null;
      phonePendingGen = -1;
    }
    closeFrozenFrame();
    phoneLastFrameSize = { w: 0, h: 0 };
    if (phoneGl) {
      phoneGl.clearColor(0, 0, 0, 0);
      phoneGl.clear(phoneGl.COLOR_BUFFER_BIT);
    }
    syncPhoneEmptyLabel();
  }

  function syncPhoneEmptyLabel() {
    var st = phoneStatus || {};
    var shouldHide = phoneHasFrame || phoneRunning || !!st.running || !!st.frozen || st.state === 'live' || st.state === 'connecting' || st.state === 'reconnecting';
    phoneEmptyLabel.hidden = shouldHide;
  }

  function closePhoneDecoder() {
    if (phonePendingFrame) {
      phonePendingFrame.close();
      phonePendingFrame = null;
    }
    if (phoneDecoder) {
      try {
        if (phoneDecoder.state !== 'closed') phoneDecoder.close();
      } catch (e) {}
      phoneDecoder = null;
    }
    phoneNeedsKey = true;
  }

  function updatePhoneAutoInvert(frame) {
    var cfg = settings.phone || {};
    if (cfg.autoInvert === false || !phoneProbeCtx) {
      phoneAutoInverted = false;
      phoneFlipCandidateSince = 0;
      return;
    }
    var now = performance.now();
    if (now - phoneLastLumaSampleMs < 400) return;
    phoneLastLumaSampleMs = now;
    try {
      phoneProbeCtx.drawImage(frame, 0, 0, 16, 16);
      var data = phoneProbeCtx.getImageData(0, 0, 16, 16).data;
      var sum = 0;
      for (var i = 0; i < data.length; i += 4) {
        sum += data[i] * 0.299 + data[i + 1] * 0.587 + data[i + 2] * 0.114;
      }
      var avg = sum / (256 * 255);
      var wantFlip = phoneAutoInverted ? avg > 0.55 : avg > 0.72;
      if (wantFlip !== phoneAutoInverted) {
        if (phoneFlipCandidateSince === 0) {
          phoneFlipCandidateSince = now;
        } else if (now - phoneFlipCandidateSince >= 600) {
          phoneAutoInverted = wantFlip;
          phoneFlipCandidateSince = 0;
        }
      } else {
        phoneFlipCandidateSince = 0;
      }
    } catch (e) {}
  }

  function fitPhoneCanvas(fw, fh) {
    var cw = phoneStage.clientWidth;
    var ch = phoneStage.clientHeight;
    if (cw <= 0 || ch <= 0 || fw <= 0 || fh <= 0) return;
    var dpr = window.devicePixelRatio || 1;
    var scale = Math.min(cw / fw, ch / fh);
    var dw = Math.max(1, Math.round(fw * scale));
    var dh = Math.max(1, Math.round(fh * scale));
    var bw = Math.max(1, Math.round(dw * dpr));
    var bh = Math.max(1, Math.round(dh * dpr));
    if (phoneCanvas.width !== bw || phoneCanvas.height !== bh) {
      phoneCanvas.width = bw;
      phoneCanvas.height = bh;
    }
    phoneCanvas.style.width = dw + 'px';
    phoneCanvas.style.height = dh + 'px';
  }

  function renderPhoneFrame(frame) {
    if (!frame || !phoneGl) return;
    updatePhoneAutoInvert(frame);
    var cfg = settings.phone || {};
    var cropL = (cfg.trimLeft || 0) / 100;
    var cropR = (cfg.trimRight || 0) / 100;
    var cropT = (cfg.trimTop || 0) / 100;
    var cropB = (cfg.trimBottom || 0) / 100;
    var fw = frame.displayWidth * Math.max(0.1, 1 - cropL - cropR);
    var fh = frame.displayHeight * Math.max(0.1, 1 - cropT - cropB);
    phoneLastFrameSize = { w: fw, h: fh };
    if (fw > 0 && fh > 0) {
      fitPhoneCanvas(fw, fh);
      phoneGl.viewport(0, 0, phoneCanvas.width, phoneCanvas.height);
      phoneGl.clearColor(0, 0, 0, 0);
      phoneGl.clear(phoneGl.COLOR_BUFFER_BIT);
      var seeThrough = settings.look && settings.look.mode === 'solid' ? 0.0 : 1.0;
      phoneGl.uniform1f(uSeeThrough, seeThrough);
      phoneGl.uniform1f(uCutoff, (cfg.darkCutoff != null ? cfg.darkCutoff : 18) / 100);
      phoneGl.uniform1f(uBacking, (cfg.backingPercent != null ? cfg.backingPercent : 35) / 100);
      phoneGl.uniform1f(uInvert, phoneAutoInverted ? 1.0 : 0.0);
      phoneGl.uniform4f(uCrop, cropL, cropT, cropR, cropB);
      phoneGl.bindTexture(phoneGl.TEXTURE_2D, phoneGlTex);
      phoneGl.texImage2D(phoneGl.TEXTURE_2D, 0, phoneGl.RGBA, phoneGl.RGBA, phoneGl.UNSIGNED_BYTE, frame);
      var downscaling =
        frame.displayWidth > phoneCanvas.width * 1.15 ||
        frame.displayHeight > phoneCanvas.height * 1.15;
      if (downscaling) {
        phoneGl.generateMipmap(phoneGl.TEXTURE_2D);
        phoneGl.texParameteri(phoneGl.TEXTURE_2D, phoneGl.TEXTURE_MIN_FILTER, phoneGl.LINEAR_MIPMAP_LINEAR);
      } else {
        phoneGl.texParameteri(phoneGl.TEXTURE_2D, phoneGl.TEXTURE_MIN_FILTER, phoneGl.LINEAR);
      }
      phoneGl.texParameteri(phoneGl.TEXTURE_2D, phoneGl.TEXTURE_MAG_FILTER, phoneGl.LINEAR);
      phoneGl.drawArrays(phoneGl.TRIANGLE_STRIP, 0, 4);
      phoneHasFrame = true;
      syncPhoneEmptyLabel();
    }
  }

  function isPhoneTabVisible() {
    return !collapsed && !document.hidden && settings.activeTab === 'phone';
  }

  function drawNewestPhoneFrame() {
    phoneRafScheduled = false;
    var frame = phonePendingFrame;
    var frameGen = phonePendingGen;
    phonePendingFrame = null;
    phonePendingGen = -1;
    if (!frame) return;
    var res = phoneFrameHolder.acceptFrame(
      frame,
      frameGen,
      phoneActiveGen,
      phoneRunning,
      !!phoneStatus.frozen,
      isPhoneTabVisible()
    );
    syncFrameRef();
    if (!res.accepted) return;
    if (res.shouldDraw && res.frame) {
      renderPhoneFrame(res.frame);
    } else {
      syncPhoneEmptyLabel();
    }
  }

  function schedulePhoneDraw(frame) {
    var msgGen = phoneDecodeGen;
    // While the Phone tab is hidden (e.g. on AI tab, collapsed, or hidden), update the latest
    // raw VideoFrame immediately instead of waiting on requestAnimationFrame so `See phone`
    // always sends the newest live picture.
    if (!isPhoneTabVisible()) {
      phoneFrameHolder.acceptFrame(
        frame,
        msgGen,
        phoneActiveGen,
        phoneRunning,
        !!phoneStatus.frozen,
        false
      );
      syncFrameRef();
      return;
    }
    if (!phoneRunning || msgGen !== phoneActiveGen || (phoneStatus.frozen && phoneFrameHolder.get().hasFrame)) {
      try {
        frame.close();
      } catch (e) {}
      return;
    }
    if (phonePendingFrame) {
      try {
        phonePendingFrame.close();
      } catch (e) {}
    }
    phonePendingFrame = frame;
    phonePendingGen = msgGen;
    if (!phoneRafScheduled) {
      phoneRafScheduled = true;
      requestAnimationFrame(drawNewestPhoneFrame);
    }
  }

  async function pickPhoneCodec() {
    if (typeof VideoDecoder === 'undefined') return null;
    var candidates = ['avc1.42E01F', 'avc1.420028', 'avc1.4D4028', 'avc1.640028', 'avc1.640033'];
    for (var i = 0; i < candidates.length; i++) {
      try {
        var res = await VideoDecoder.isConfigSupported({ codec: candidates[i], optimizeForLatency: true });
        if (res.supported) return candidates[i];
      } catch (e) {}
    }
    return null;
  }

  function ensurePhoneDecoder() {
    if (phoneDecoder && phoneDecoder.state === 'configured') return;
    closePhoneDecoder();
    phoneDecoder = new VideoDecoder({
      output: function (frame) {
        schedulePhoneDraw(frame);
      },
      error: function () {
        phoneNeedsKey = true;
      }
    });
    phoneDecoder.configure({ codec: phoneCodec, optimizeForLatency: true });
  }

  function handlePhonePacket(raw) {
    if (!raw) return;
    var buf = raw instanceof ArrayBuffer ? raw : raw.buffer ? raw.buffer : null;
    var msg = P.parseEnvelope(buf);
    if (!P.shouldAcceptPacket(msg, phoneActiveGen, phoneRunning)) return;
    if (msg.type === 'session') {
      phoneNeedsKey = true;
      return;
    }
    if (msg.isConfig) {
      phoneSpsPps = new Uint8Array(msg.payload);
      phoneNeedsKey = true;
      return;
    }
    if (phoneNeedsKey) {
      if (!msg.isKey) return;
      ensurePhoneDecoder();
      phoneNeedsKey = false;
    }
    if (!phoneDecoder || phoneDecoder.state !== 'configured') return;
    phoneDecodeGen = phoneActiveGen;
    var data = msg.isKey && phoneSpsPps ? P.concatBytes(phoneSpsPps, msg.payload) : msg.payload;
    try {
      phoneDecoder.decode(
        new EncodedVideoChunk({
          type: msg.isKey ? 'key' : 'delta',
          timestamp: msg.ptsUs,
          data: data
        })
      );
    } catch (e) {
      phoneNeedsKey = true;
    }
  }

  async function startPhoneStream() {
    var codec = await pickPhoneCodec();
    if (!codec) {
      invoke('report_decoder_unsupported_cmd').catch(function () {});
      return;
    }
    phoneCodec = codec;
    phoneSpsPps = null;
    phoneNeedsKey = true;
    phoneRunning = true;
    var ch = new Channel();
    ch.onmessage = handlePhonePacket;
    try {
      var gen = await invoke('start_phone_stream_cmd', { channel: ch });
      if (phoneRunning) {
        phoneActiveGen = gen;
      }
    } catch (err) {
      phoneRunning = false;
      phoneActiveGen = -1;
      showNotice(String(err || 'Could not start phone stream.'));
      renderSideBar();
    }
  }

  function stopPhoneStream() {
    phoneRunning = false;
    phoneActiveGen = -1;
    phoneSpsPps = null;
    phoneHasFrame = false;
    closeFrozenFrame();
    closePhoneDecoder();
    phoneCanvas.classList.remove('dimmed');
    syncPhoneEmptyLabel();
    invoke('stop_phone_stream_cmd').catch(function () {});
    renderSideBar();
  }

  function formatQualityLabel(mode) {
    if (mode === 'fast') return 'Fast';
    if (mode === 'clear') return 'Clear';
    return 'Balanced';
  }

  function renderPhoneStatus() {
    var st = phoneStatus || {};
    var qLabel = formatQualityLabel(st.qualityMode || (settings.phone && settings.phone.qualityMode));
    var sizeLabel =
      Array.isArray(st.videoSize) && st.videoSize[0] > 0 && st.videoSize[1] > 0
        ? st.videoSize[0] + '×' + st.videoSize[1]
        : '';
    var meta = [qLabel, sizeLabel].filter(Boolean).join(' · ');
    if (st.frozen) {
      phoneDot.className = 'phone-dot amber';
      phoneStatusText.textContent = 'FROZEN' + (st.deviceName ? ' · ' + st.deviceName : '') + (meta ? ' · ' + meta : '');
    } else {
      phoneDot.className = 'phone-dot ' + P.dotClassForState(st.state);
      var baseText = st.state === 'live' ? st.deviceName || 'Live' : st.message || 'Disconnected';
      phoneStatusText.textContent = st.state === 'live' && meta ? baseText + ' · ' + meta : baseText;
    }
    phoneCanvas.classList.toggle('dimmed', st.state === 'reconnecting' || st.state === 'disconnected');
    var controlActive = !!st.controlOn && !st.frozen;
    phoneCanvas.classList.toggle('control-on', controlActive);
    phoneControlPill.classList.toggle('on', controlActive);
    phoneControlPill.textContent = st.frozen
      ? 'Frozen'
      : controlActive
      ? 'Control: On'
      : 'Control: Off';
    syncPhoneEmptyLabel();
    pushInteractiveRects();
    var devs = Array.isArray(st.devices) ? st.devices : [];
    var devsKey = devs
      .map(function (d) {
        return d.serial + ':' + d.label;
      })
      .join('|');
    if (devsKey !== lastRenderedDevicesKey) {
      lastRenderedDevicesKey = devsKey;
      phoneDeviceBar.innerHTML = '';
      if (devs.length > 1) {
        phoneDeviceBar.hidden = false;
        for (var i = 0; i < devs.length; i++) {
          (function (d) {
            var b = document.createElement('button');
            b.type = 'button';
            b.className = 'bar-btn';
            b.textContent = d.label;
            b.addEventListener('click', function () {
              invoke('select_phone_device_cmd', { serial: d.serial }).catch(function () {});
            });
            phoneDeviceBar.appendChild(b);
          })(devs[i]);
        }
      } else {
        phoneDeviceBar.hidden = true;
      }
      pushInteractiveRects();
    }
    renderSideBar();
  }

  var expandedHeard = {};
  var collapsed = false;
  var displayOpen = false;
  var hoverTopBar = false;
  var hoverSideBar = false;
  var sidebarPinned = false;
  var sidebarHideTimer = null;
  var textInputActive = false;
  var endingByKey = false;
  var noticeTimer = null;
  var lastDpr = window.devicePixelRatio || 1;

  function showNotice(text) {
    if (!text) {
      noticeBox.hidden = true;
      noticeBox.textContent = '';
      pillTab.textContent = settings.activeTab === 'phone' ? 'Phone' : 'AI';
      return;
    }
    noticeBox.textContent = text;
    noticeBox.hidden = false;
    if (collapsed) {
      pillTab.textContent = 'Note';
    }
    if (noticeTimer) clearTimeout(noticeTimer);
    noticeTimer = setTimeout(function () {
      noticeBox.hidden = true;
      noticeBox.textContent = '';
      pillTab.textContent = settings.activeTab === 'phone' ? 'Phone' : 'AI';
    }, 3000);
  }

  function isVisibleElement(el) {
    if (!el || el.hidden) return false;
    var r = el.getBoundingClientRect();
    return r.width > 0 && r.height > 0;
  }

  function collectInteractiveRects() {
    var dpr = window.devicePixelRatio || 1;
    if (collapsed) {
      return toPhysicalRects([pill.getBoundingClientRect()], dpr);
    }
    var domRects = [];
    var nodes = document.querySelectorAll('#frame [data-interactive="true"]');
    for (var i = 0; i < nodes.length; i++) {
      if (isVisibleElement(nodes[i])) {
        domRects.push(nodes[i].getBoundingClientRect());
      }
    }
    if (settings.activeTab === 'ai' && isVisibleElement(historyScroll)) {
      var strip = scrollbarStripRect(
        historyScroll.getBoundingClientRect(),
        historyScroll.scrollHeight,
        historyScroll.clientHeight,
        12,
        'right'
      );
      if (strip) {
        domRects.push(strip);
      }
    }
    // Only include the phone picture box when Control phone is ON AND NOT Frozen.
    // Empty margins and frozen pictures always stay click-through.
    if (
      settings.activeTab === 'phone' &&
      phoneStatus.controlOn &&
      !phoneStatus.frozen &&
      phoneHasFrame &&
      isVisibleElement(phoneCanvas)
    ) {
      domRects.push(phoneCanvas.getBoundingClientRect());
    }
    return toPhysicalRects(domRects, dpr);
  }

  function pushInteractiveRects() {
    invoke('set_interactive_rects', { rects: collectInteractiveRects() }).catch(function () {});
  }

  function syncTopBarExpanded() {
    var autoHide = !settings.look || settings.look.topBarAutoHide !== false;
    frame.classList.toggle('topbar-autohide', autoHide);
    topbar.classList.toggle('expanded', hoverTopBar || displayOpen || !autoHide);
    // Keep Display popup positioned directly under the top bar at any size or wrapping!
    var tbHeight = topbar.getBoundingClientRect().height || 38;
    displayPanel.style.top = Math.round(tbHeight + 8) + 'px';
    pushInteractiveRects();
  }

  function syncSideBarVisibility() {
    var autoHide = !settings.sideBar || settings.sideBar.autoHide !== false;
    var isOpen = sidebarPinned || hoverSideBar || !autoHide;
    var isLeft = settings.sideBar && settings.sideBar.side === 'left';
    frame.classList.toggle('sidebar-autohide', autoHide);
    frame.classList.toggle('sidebar-open', isOpen);
    frame.classList.toggle('sidebar-pinned', autoHide && sidebarPinned);
    // Point chevron inward when closed, outward when open.
    if (isLeft) {
      handleChev.textContent = isOpen ? '‹' : '›';
    } else {
      handleChev.textContent = isOpen ? '›' : '‹';
    }
    pushInteractiveRects();
  }

  function setDisplayPanelOpen(open) {
    displayOpen = !!open;
    displayPanel.hidden = !displayOpen;
    syncTopBarExpanded();
  }

  function applyLook() {
    var mode = settings.look.mode === 'solid' ? 'solid' : 'seethrough';
    var opacity = Math.max(20, Math.min(100, settings.look.opacityPercent || 72));
    var textSize = Math.max(85, Math.min(135, settings.look.textSizePercent || 100));
    var phoneOp = Math.max(
      20,
      Math.min(100, settings.phone && settings.phone.pictureOpacity != null ? settings.phone.pictureOpacity : 92)
    );

    var alpha = mode === 'solid' ? 1 : opacity / 100;
    document.documentElement.style.setProperty('--surface-alpha', String(alpha));
    document.documentElement.style.setProperty('--text-scale', String(textSize / 100));
    document.documentElement.style.setProperty('--phone-opacity', String(phoneOp / 100));

    lookToggleBtn.textContent = mode === 'solid' ? 'Solid' : 'See-thru';
    lookToggleBtn.classList.toggle('active', mode === 'seethrough');
    modeSeethroughBtn.classList.toggle('active', mode === 'seethrough');
    modeSolidBtn.classList.toggle('active', mode === 'solid');
    opacitySlider.value = String(opacity);
    opacitySlider.disabled = mode === 'solid';
    opacityVal.textContent = opacity + '%';
    opacityHint.hidden = mode !== 'solid';
    phoneOpacitySlider.value = String(phoneOp);
    phoneOpacityVal.textContent = phoneOp + '%';
    textSizeSlider.value = String(textSize);
    textSizeVal.textContent = textSize + '%';
    syncTopBarExpanded();
  }

  function applySideBarSide() {
    var side = settings.sideBar.side === 'left' ? 'left' : 'right';
    frame.classList.toggle('side-left', side === 'left');
    frame.classList.toggle('side-right', side === 'right');
    handleChev.textContent = side === 'left' ? '›' : '‹';
    sideLeftBtn.classList.toggle('active', side === 'left');
    sideRightBtn.classList.toggle('active', side === 'right');
    syncSideBarVisibility();
  }

  function captureCleanPhoneJpegBytes(frame) {
    return new Promise(function (resolve, reject) {
      if (!frame || !frame.displayWidth || !frame.displayHeight) {
        reject(new Error('No phone picture available. Start mirroring first.'));
        return;
      }
      var rect = P.cropRectForTrim(frame.displayWidth, frame.displayHeight, settings.phone);
      var off = document.createElement('canvas');
      off.width = rect.sw;
      off.height = rect.sh;
      var ctx = off.getContext('2d');
      if (!ctx) {
        reject(new Error('Could not read the phone picture.'));
        return;
      }
      try {
        // Draw directly from the raw decoded VideoFrame (never `#phone-canvas`) so auto-invert,
        // dark cutoff, backing, opacity, and See-through effects are never baked into the image.
        ctx.drawImage(frame, rect.sx, rect.sy, rect.sw, rect.sh, 0, 0, rect.sw, rect.sh);
      } catch (e) {
        reject(new Error('Could not read the phone picture.'));
        return;
      }
      off.toBlob(
        function (blob) {
          if (!blob) {
            reject(new Error('Could not encode the phone picture.'));
            return;
          }
          blob
            .arrayBuffer()
            .then(function (buf) {
              resolve(Array.from(new Uint8Array(buf)));
            })
            .catch(function () {
              reject(new Error('Could not read the phone picture.'));
            });
        },
        'image/jpeg',
        0.9
      );
    });
  }

  function triggerSeePhone() {
    if (seePhoneInFlight) return;
    var cur = phoneFrameHolder.get();
    if (!phoneRunning || !cur.hasFrame || !cur.frame || cur.gen <= 0) {
      showNotice('No phone picture available. Start mirroring first.');
      return;
    }
    var frameGen = cur.gen;
    seePhoneInFlight = true;
    captureCleanPhoneJpegBytes(cur.frame)
      .then(function (bytes) {
        var latest = phoneFrameHolder.get();
        if (!phoneRunning || !latest.hasFrame || latest.gen !== frameGen) {
          showNotice('No phone picture available. Start mirroring first.');
          return;
        }
        return invoke('see_phone_cmd', { jpegBytes: bytes, streamGen: frameGen });
      })
      .catch(function (err) {
        if (err) {
          showNotice(String(err.message || err));
        }
      })
      .finally(function () {
        seePhoneInFlight = false;
      });
  }

  function handleSideButtonClick(btnDef) {
    if (btnDef.note) {
      showNotice(btnDef.note);
      return;
    }
    if (btnDef.id === 'meeting') {
      invoke('toggle_meeting_cmd').catch(function () {});
    } else if (btnDef.id === 'listen') {
      invoke('listen_cmd').catch(function () {});
    } else if (btnDef.id === 'see') {
      invoke('see_screen_cmd').catch(function () {});
    } else if (btnDef.id === 'seePhone') {
      triggerSeePhone();
    } else if (btnDef.id === 'retry') {
      invoke('retry_ai_cmd').catch(function () {});
    } else if (btnDef.id === 'cancel') {
      invoke('cancel_ai_cmd').catch(function () {});
    } else if (btnDef.id === 'clearHistory') {
      invoke('clear_history_cmd').catch(function () {});
    } else if (btnDef.id === 'newTopic') {
      invoke('new_topic_cmd').catch(function () {});
    } else if (btnDef.id === 'startStop') {
      if (phoneRunning || phoneStatus.running) {
        stopPhoneStream();
      } else {
        startPhoneStream();
      }
    } else if (btnDef.id === 'freeze') {
      invoke('toggle_phone_freeze_cmd').catch(function () {});
    } else if (btnDef.id === 'controlPhone') {
      if (phoneStatus.frozen) {
        showNotice('Unfreeze to turn Control phone on.');
        return;
      }
      invoke('toggle_phone_control_cmd').catch(function () {});
    } else if (btnDef.id === 'scrollUp') {
      if (phoneStatus.frozen) return;
      invoke('phone_scroll_button_cmd', { direction: 1.0 }).catch(function (err) {
        showNotice(String(err || 'Scroll blocked by the phone'));
      });
    } else if (btnDef.id === 'scrollDown') {
      if (phoneStatus.frozen) return;
      invoke('phone_scroll_button_cmd', { direction: -1.0 }).catch(function (err) {
        showNotice(String(err || 'Scroll blocked by the phone'));
      });
    } else if (btnDef.id === 'scrollLeft') {
      if (phoneStatus.frozen) return;
      invoke('phone_scroll_button_cmd', { direction: 1.0, axis: 'x' }).catch(function (err) {
        showNotice(String(err || 'Scroll blocked by the phone'));
      });
    } else if (btnDef.id === 'scrollRight') {
      if (phoneStatus.frozen) return;
      invoke('phone_scroll_button_cmd', { direction: -1.0, axis: 'x' }).catch(function (err) {
        showNotice(String(err || 'Scroll blocked by the phone'));
      });
    } else if (btnDef.id === 'fastClear') {
      invoke('toggle_phone_quality_cmd').catch(function (err) {
        showNotice(String(err || 'Could not switch quality.'));
      });
    }
  }

  function renderSideBar() {
    var tab = settings.activeTab === 'phone' ? 'phone' : 'ai';
    var configured = tab === 'phone' ? settings.sideBar.phoneButtons : settings.sideBar.aiButtons;
    var buttons = layout.resolveButtons(tab, configured, tab === 'ai' && aiState.busy);
    var nextKey =
      tab +
      ':' +
      buttons
        .map(function (b) {
          return b.id;
        })
        .join(',');

    // Only rebuild button elements when the set of button IDs actually changes.
    if (nextKey !== lastRenderedSidebarKey) {
      lastRenderedSidebarKey = nextKey;
      sidebarButtonEls = {};
      sidebar.innerHTML = '';
      for (var i = 0; i < buttons.length; i++) {
        (function (btnDef) {
          var el = document.createElement('button');
          el.type = 'button';
          var iconWrap = document.createElement('span');
          iconWrap.innerHTML = ICONS[btnDef.id] || '';
          var labelSpan = document.createElement('span');
          el.appendChild(iconWrap);
          el.appendChild(labelSpan);
          el.addEventListener('click', function () {
            handleSideButtonClick(btnDef);
          });
          sidebarButtonEls[btnDef.id] = { el: el, iconWrap: iconWrap, labelSpan: labelSpan };
          sidebar.appendChild(el);
        })(buttons[i]);
      }
      pushInteractiveRects();
    }

    for (var j = 0; j < buttons.length; j++) {
      var def = buttons[j];
      var ref = sidebarButtonEls[def.id];
      if (!ref) continue;
      var isMeetingOn = def.id === 'meeting' && meetingStatus.state !== 'off';
      var isPhoneLive = def.id === 'startStop' && (phoneRunning || phoneStatus.running);
      var isFreezeOn = def.id === 'freeze' && !!phoneStatus.frozen;
      var isControlOn = def.id === 'controlPhone' && !!phoneStatus.controlOn;
      var nextClass =
        def.id === 'cancel'
          ? 'side-btn side-btn-cancel'
          : isMeetingOn
          ? 'side-btn side-btn-meeting-on'
          : isPhoneLive
          ? 'side-btn side-btn-live'
          : isFreezeOn
          ? 'side-btn side-btn-active'
          : isControlOn
          ? 'side-btn side-btn-control-on'
          : 'side-btn';
      var nextLabel =
        def.id === 'meeting'
          ? isMeetingOn
            ? 'Meeting: On'
            : 'Meeting: Off'
          : def.id === 'startStop'
          ? isPhoneLive
            ? 'Stop'
            : 'Start'
          : def.id === 'freeze'
          ? isFreezeOn
            ? 'Unfreeze'
            : 'Freeze'
          : def.id === 'controlPhone'
          ? isControlOn
            ? 'Control: On'
            : 'Control phone'
          : def.id === 'fastClear'
          ? (settings.phone && settings.phone.qualityMode === 'fast'
              ? 'Mode: Fast'
              : settings.phone && settings.phone.qualityMode === 'clear'
              ? 'Mode: Clear'
              : 'Fast / Clear')
          : def.label;
      var nextIcon = def.id === 'startStop' ? (isPhoneLive ? ICONS.stop : ICONS.startStop) : null;
      if (nextIcon && ref.iconWrap.innerHTML !== nextIcon) ref.iconWrap.innerHTML = nextIcon;
      if (ref.el.className !== nextClass) ref.el.className = nextClass;
      if (ref.labelSpan.textContent !== nextLabel) ref.labelSpan.textContent = nextLabel;
    }
  }

  function copyViaRust(text, btnEl, defaultLabel) {
    invoke('copy_text_cmd', { text: text })
      .then(function () {
        btnEl.textContent = 'Copied';
        setTimeout(function () {
          btnEl.textContent = defaultLabel;
        }, 1200);
      })
      .catch(function (err) {
        showNotice(String(err || 'Could not copy.'));
      });
  }

  function renderAiState() {
    if (aiState.error) {
      aiError.hidden = false;
      aiError.textContent = aiState.error;
    } else {
      aiError.hidden = true;
      aiError.textContent = '';
    }

    if (aiState.busy) {
      streamingCard.hidden = false;
      var stageText =
        aiState.stage === 'capturing'
          ? 'Capturing screen…'
          : aiState.stage === 'transcribing'
          ? 'Transcribing…'
          : aiState.stage === 'searching'
          ? 'Searching web…'
          : aiState.stage === 'streaming'
          ? 'Answering…'
          : 'Thinking…';
      streamingStage.textContent = stageText;
      streamingLabel.textContent = aiState.streamingLabel || '';
      streamingBody.textContent = aiState.streamingText || '';
    } else {
      streamingCard.hidden = true;
      streamingBody.textContent = '';
    }

    if (aiState.historyCollapsed && aiState.history.length > 0) {
      showHistoryBtn.hidden = false;
      showHistoryBtn.textContent = 'Show history (' + aiState.history.length + ')';
      historyScroll.hidden = true;
    } else {
      showHistoryBtn.hidden = true;
      historyScroll.hidden = false;
    }

    var historyKey =
      (aiState.historyCollapsed ? 'C' : 'O') +
      '|' +
      aiState.history
        .map(function (it) {
          return it.id + ':' + (expandedHeard[it.id] ? '1' : '0') + ':' + (it.answer || '').length;
        })
        .join(',');

    if (historyKey !== lastRenderedHistoryKey) {
      lastRenderedHistoryKey = historyKey;
      historyScroll.innerHTML = '';
      if (!aiState.historyCollapsed) {
        for (var i = 0; i < aiState.history.length; i++) {
          (function (item) {
            var card = document.createElement('div');
            card.className = 'answer-card';

            var head = document.createElement('div');
            head.className = 'card-head';

            var tags = Array.isArray(item.tags) ? item.tags : [];
            var usedNoWeb = false;
            for (var t = 0; t < tags.length; t++) {
              var tagEl = document.createElement('span');
              if (tags[t] === 'no web') {
                usedNoWeb = true;
                tagEl.className = 'card-tag card-tag-warn';
              } else {
                tagEl.className = 'card-tag';
              }
              tagEl.textContent = tags[t];
              head.appendChild(tagEl);
            }

            var promptEl = document.createElement('span');
            promptEl.className = 'card-prompt';
            promptEl.textContent = item.promptLabel || '';
            head.appendChild(promptEl);

            var copyBtn = document.createElement('button');
            copyBtn.type = 'button';
            copyBtn.className = 'copy-btn';
            copyBtn.setAttribute('data-interactive', 'true');
            copyBtn.textContent = 'Copy';
            copyBtn.addEventListener('click', function () {
              copyViaRust(item.answer || '', copyBtn, 'Copy');
            });
            head.appendChild(copyBtn);
            card.appendChild(head);

            if (usedNoWeb) {
              var noWebNote = document.createElement('div');
              noWebNote.className = 'no-web-note';
              noWebNote.textContent = 'Web search was not used.';
              card.appendChild(noWebNote);
            }

            if (item.heard) {
              var heardWrap = document.createElement('div');
              heardWrap.className = 'heard-wrap';
              var isOpen = !!expandedHeard[item.id];
              var heardBtn = document.createElement('button');
              heardBtn.type = 'button';
              heardBtn.className = 'heard-toggle';
              heardBtn.setAttribute('data-interactive', 'true');
              heardBtn.textContent = isOpen ? 'Heard ▾' : 'Heard ▸';
              var heardText = document.createElement('div');
              heardText.className = 'heard-text';
              heardText.textContent = item.heard;
              heardText.hidden = !isOpen;
              heardBtn.addEventListener('click', function () {
                expandedHeard[item.id] = !expandedHeard[item.id];
                renderAiState();
              });
              heardWrap.appendChild(heardBtn);
              heardWrap.appendChild(heardText);
              card.appendChild(heardWrap);
            }

            var bodyEl = document.createElement('div');
            bodyEl.className = 'card-body';
            bodyEl.textContent = item.answer || '';
            card.appendChild(bodyEl);

            var sources = Array.isArray(item.sources) ? item.sources : [];
            if (sources.length > 0) {
              var srcList = document.createElement('div');
              srcList.className = 'sources-list';
              for (var s = 0; s < sources.length; s++) {
                (function (url) {
                  var row = document.createElement('div');
                  row.className = 'source-row';
                  var addr = document.createElement('span');
                  addr.className = 'source-url';
                  addr.textContent = url;
                  row.appendChild(addr);

                  var copyLinkBtn = document.createElement('button');
                  copyLinkBtn.type = 'button';
                  copyLinkBtn.className = 'copy-btn';
                  copyLinkBtn.setAttribute('data-interactive', 'true');
                  copyLinkBtn.textContent = 'Copy link';
                  copyLinkBtn.addEventListener('click', function () {
                    copyViaRust(url, copyLinkBtn, 'Copy link');
                  });
                  row.appendChild(copyLinkBtn);
                  srcList.appendChild(row);
                })(sources[s]);
              }
              card.appendChild(srcList);
            }

            historyScroll.appendChild(card);
          })(aiState.history[i]);
        }
      }
      pushInteractiveRects();
    }

    renderSideBar();
  }

  function applyShellState() {
    var tab = settings.activeTab === 'phone' ? 'phone' : 'ai';
    frame.hidden = collapsed;
    pill.hidden = !collapsed;
    pillTab.textContent = tab === 'phone' ? 'Phone' : 'AI';
    tabPhoneBtn.classList.toggle('active', tab === 'phone');
    tabAiBtn.classList.toggle('active', tab === 'ai');
    aiPane.hidden = tab !== 'ai';
    phonePane.hidden = tab !== 'phone';
    if (collapsed) {
      setDisplayPanelOpen(false);
    } else if (tab === 'phone' && phoneFrozenFrame) {
      requestAnimationFrame(function () {
        if (phoneFrozenFrame && isPhoneTabVisible()) {
          renderPhoneFrame(phoneFrozenFrame);
        }
      });
    }
    renderAiState();
  }

  function saveLook() {
    if (phoneFrozenFrame) {
      renderPhoneFrame(phoneFrozenFrame);
    }
    invoke('update_look_cmd', { look: settings.look })
      .then(function (updated) {
        if (updated) settings = updated;
      })
      .catch(function () {});
  }

  function savePhoneOpacity() {
    invoke('update_phone_settings_cmd', { payload: settings.phone })
      .then(function (updated) {
        if (updated) settings = updated;
      })
      .catch(function () {});
  }

  // Hover logic for top bar extra row
  topbar.addEventListener('mouseenter', function () {
    hoverTopBar = true;
    syncTopBarExpanded();
  });
  topbar.addEventListener('mouseleave', function () {
    hoverTopBar = false;
    syncTopBarExpanded();
  });

  // Hover + Click-to-Toggle logic for floating auto-hide side bar.
  // - Hovering opens temporarily; moving mouse off closes if it wasn't clicked/pinned.
  // - Clicking the handle pins it open; clicking the handle again closes it.
  function openSideBarHover() {
    if (sidebarHideTimer) {
      clearTimeout(sidebarHideTimer);
      sidebarHideTimer = null;
    }
    if (!hoverSideBar) {
      hoverSideBar = true;
      syncSideBarVisibility();
    }
  }
  function scheduleCloseSideBar() {
    if (sidebarPinned) return;
    if (sidebarHideTimer) clearTimeout(sidebarHideTimer);
    sidebarHideTimer = setTimeout(function () {
      if (sidebarPinned) return;
      hoverSideBar = false;
      syncSideBarVisibility();
    }, 220);
  }
  sidebarHandle.addEventListener('click', function (e) {
    e.stopPropagation();
    if (sidebarHideTimer) {
      clearTimeout(sidebarHideTimer);
      sidebarHideTimer = null;
    }
    if (sidebarPinned) {
      sidebarPinned = false;
      hoverSideBar = false;
    } else {
      sidebarPinned = true;
      hoverSideBar = true;
    }
    syncSideBarVisibility();
  });
  sidebarHandle.addEventListener('mouseenter', openSideBarHover);
  sidebarHandle.addEventListener('mouseleave', scheduleCloseSideBar);
  sidebar.addEventListener('mouseenter', openSideBarHover);
  sidebar.addEventListener('mouseleave', scheduleCloseSideBar);

  dragRow.addEventListener('mousedown', function (e) {
    if (e.button !== 0 || e.target.closest('button, input')) return;
    appWindow.startDragging().catch(function () {});
  });

  pill.addEventListener('mousedown', function (e) {
    if (e.button !== 0 || e.target.closest('button')) return;
    appWindow.startDragging().catch(function () {});
  });

  tabPhoneBtn.addEventListener('click', function () {
    setDisplayPanelOpen(false);
    if (settings.activeTab === 'phone') return;
    settings.activeTab = 'phone';
    applyShellState();
    invoke('switch_tab_cmd', { tab: 'phone' }).catch(function () {});
  });

  tabAiBtn.addEventListener('click', function () {
    setDisplayPanelOpen(false);
    if (settings.activeTab === 'ai') return;
    settings.activeTab = 'ai';
    applyShellState();
    invoke('switch_tab_cmd', { tab: 'ai' }).catch(function () {});
  });

  lookToggleBtn.addEventListener('click', function () {
    settings.look.mode = settings.look.mode === 'solid' ? 'seethrough' : 'solid';
    applyLook();
    saveLook();
  });

  displayMenuBtn.addEventListener('click', function () {
    setDisplayPanelOpen(!displayOpen);
  });

  collapseBtn.addEventListener('click', function () {
    sidebarPinned = false;
    hoverSideBar = false;
    collapsed = true;
    applyShellState();
    invoke('set_collapsed_cmd', { collapsed: true }).catch(function () {});
  });

  expandBtn.addEventListener('click', function () {
    collapsed = false;
    applyShellState();
    invoke('set_collapsed_cmd', { collapsed: false }).catch(function () {});
  });

  settingsBtn.addEventListener('click', function () {
    setDisplayPanelOpen(false);
    invoke('toggle_settings_cmd').catch(function () {});
  });

  hideBtn.addEventListener('click', function () {
    sidebarPinned = false;
    hoverSideBar = false;
    setDisplayPanelOpen(false);
    invoke('hide_overlay_cmd').catch(function () {});
  });

  panicBtn.addEventListener('click', function () {
    invoke('panic_cmd').catch(function () {});
  });

  pillPanicBtn.addEventListener('click', function () {
    invoke('panic_cmd').catch(function () {});
  });

  showHistoryBtn.addEventListener('click', function () {
    invoke('show_history_cmd').catch(function () {});
  });

  modeSeethroughBtn.addEventListener('click', function () {
    settings.look.mode = 'seethrough';
    applyLook();
    saveLook();
  });

  modeSolidBtn.addEventListener('click', function () {
    settings.look.mode = 'solid';
    applyLook();
    saveLook();
  });

  opacitySlider.addEventListener('input', function () {
    settings.look.opacityPercent = Number(opacitySlider.value) || 72;
    applyLook();
  });
  opacitySlider.addEventListener('change', saveLook);

  phoneOpacitySlider.addEventListener('input', function () {
    if (!settings.phone) settings.phone = {};
    settings.phone.pictureOpacity = Number(phoneOpacitySlider.value) || 92;
    applyLook();
  });
  phoneOpacitySlider.addEventListener('change', savePhoneOpacity);

  textSizeSlider.addEventListener('input', function () {
    settings.look.textSizePercent = Number(textSizeSlider.value) || 100;
    applyLook();
    pushInteractiveRects();
  });
  textSizeSlider.addEventListener('change', saveLook);

  sideLeftBtn.addEventListener('click', function () {
    settings.sideBar.side = 'left';
    applySideBarSide();
    invoke('set_side_bar_side_cmd', { side: 'left' }).catch(function () {});
  });

  sideRightBtn.addEventListener('click', function () {
    settings.sideBar.side = 'right';
    applySideBarSide();
    invoke('set_side_bar_side_cmd', { side: 'right' }).catch(function () {});
  });

  var resizeHandles = document.querySelectorAll('[data-resize]');
  for (var i = 0; i < resizeHandles.length; i++) {
    resizeHandles[i].addEventListener('mousedown', function (e) {
      if (e.button !== 0 || collapsed) return;
      var dir = e.currentTarget.getAttribute('data-resize');
      if (dir) appWindow.startResizeDragging(dir).catch(function () {});
    });
  }

  // Question box focus & send flow (single-line)
  function startTextInput() {
    if (textInputActive) return;
    textInputActive = true;
    invoke('begin_text_input_cmd')
      .then(function () {
        if (textInputActive) questionInput.focus();
      })
      .catch(function () {
        textInputActive = false;
      });
  }

  function stopTextInput(restoreFocus) {
    if (!textInputActive) return;
    textInputActive = false;
    invoke('end_text_input_cmd', { restoreFocus: !!restoreFocus }).catch(function () {});
  }

  function submitQuestion() {
    var q = (questionInput.value || '').trim();
    if (textInputActive) {
      endingByKey = true;
      questionInput.blur();
      stopTextInput(true);
      setTimeout(function () {
        endingByKey = false;
      }, 0);
    }
    if (!q) {
      showNotice('Type a question first.');
      return;
    }
    questionInput.value = '';
    invoke('ask_question_cmd', { question: q }).catch(function () {});
  }

  questionInput.addEventListener('mousedown', function (e) {
    if (e.button !== 0) return;
    startTextInput();
  });

  questionInput.addEventListener('keydown', function (e) {
    if (e.key === 'Enter') {
      e.preventDefault();
      submitQuestion();
    } else if (e.key === 'Escape') {
      e.preventDefault();
      endingByKey = true;
      questionInput.blur();
      stopTextInput(true);
      setTimeout(function () {
        endingByKey = false;
      }, 0);
    }
  });

  sendBtn.addEventListener('click', function () {
    submitQuestion();
  });

  questionInput.addEventListener('blur', function () {
    if (endingByKey) return;
    stopTextInput(false);
  });

  // Phone Control mode: tap, swipe, and wheel on the phone picture (OFF at start and when Frozen).
  function phoneCanvasNormCoords(ev) {
    var r = phoneCanvas.getBoundingClientRect();
    if (r.width <= 0 || r.height <= 0) return null;
    return {
      x: Math.max(0, Math.min(1, (ev.clientX - r.left) / r.width)),
      y: Math.max(0, Math.min(1, (ev.clientY - r.top) / r.height))
    };
  }

  function endPhoneTouch(ev) {
    if (!phoneTouchActive) return;
    phoneTouchActive = false;
    var pt = ev ? phoneCanvasNormCoords(ev) : null;
    if (pt) {
      invoke('phone_touch_event_cmd', { action: 1, normX: pt.x, normY: pt.y }).catch(function () {});
    } else {
      invoke('phone_release_touch_cmd').catch(function () {});
    }
  }

  phoneCanvas.addEventListener('pointerdown', function (ev) {
    if (!phoneStatus.controlOn || phoneStatus.frozen || ev.button !== 0) return;
    var pt = phoneCanvasNormCoords(ev);
    if (!pt) return;
    ev.preventDefault();
    phoneTouchActive = true;
    try { phoneCanvas.setPointerCapture(ev.pointerId); } catch (e) {}
    invoke('phone_touch_event_cmd', { action: 0, normX: pt.x, normY: pt.y }).catch(function (err) {
      phoneTouchActive = false;
      showNotice(String(err || 'Scroll blocked by the phone'));
    });
  });

  phoneCanvas.addEventListener('pointermove', function (ev) {
    if (!phoneTouchActive || !phoneStatus.controlOn || phoneStatus.frozen) return;
    var now = performance.now();
    if (now - phoneLastTouchMoveMs < 12) return;
    phoneLastTouchMoveMs = now;
    var pt = phoneCanvasNormCoords(ev);
    if (!pt) return;
    invoke('phone_touch_event_cmd', { action: 2, normX: pt.x, normY: pt.y }).catch(function () {});
  });

  phoneCanvas.addEventListener('pointerup', endPhoneTouch);
  phoneCanvas.addEventListener('pointercancel', endPhoneTouch);
  phoneCanvas.addEventListener('lostpointercapture', function () {
    endPhoneTouch(null);
  });
  window.addEventListener('mouseup', function () {
    if (phoneTouchActive) endPhoneTouch(null);
  });

  phoneCanvas.addEventListener(
    'wheel',
    function (ev) {
      if (!phoneStatus.controlOn || phoneStatus.frozen) return;
      ev.preventDefault();
      if (Math.abs(ev.deltaY) >= Math.abs(ev.deltaX)) {
        var vy = ev.deltaY < 0 ? 1.0 : -1.0;
        invoke('phone_scroll_analog_cmd', { delta: vy }).catch(function (err) {
          showNotice(String(err || 'Scroll blocked by the phone'));
        });
      } else {
        var vx = ev.deltaX < 0 ? 1.0 : -1.0;
        invoke('phone_scroll_analog_cmd', { delta: vx, axis: 'x' }).catch(function (err) {
          showNotice(String(err || 'Scroll blocked by the phone'));
        });
      }
    },
    { passive: false }
  );

  window.addEventListener('blur', function () {
    if (phoneTouchActive) endPhoneTouch(null);
    if (endingByKey) return;
    if (document.activeElement === questionInput) questionInput.blur();
    stopTextInput(false);
  });

  listen('text_input_ended', function () {
    textInputActive = false;
    if (document.activeElement === questionInput) {
      endingByKey = true;
      questionInput.blur();
      setTimeout(function () {
        endingByKey = false;
      }, 0);
    }
  }).catch(function () {});

  listen('shell_state', function (event) {
    var payload = event.payload || {};
    if (payload.activeTab) settings.activeTab = payload.activeTab;
    if (typeof payload.collapsed === 'boolean') collapsed = payload.collapsed;
    applyShellState();
    pushInteractiveRects();
  }).catch(function () {});

  listen('settings_changed', function (event) {
    if (event.payload) {
      settings = event.payload;
      applyLook();
      applySideBarSide();
      applyShellState();
      if (phoneFrozenFrame) {
        renderPhoneFrame(phoneFrozenFrame);
      }
      renderPhoneStatus();
    }
  }).catch(function () {});

  listen('ai_state', function (event) {
    if (event.payload) {
      aiState = event.payload;
      renderAiState();
    }
  }).catch(function () {});

  listen('notice', function (event) {
    var payload = event.payload || {};
    if (payload.text) showNotice(payload.text);
  }).catch(function () {});

  function renderMeetingStatus() {
    var st = meetingStatus || { state: 'off', bufferSec: 0 };
    var dotClass = 'meeting-dot';
    var label = 'Off';
    var isLive = false;
    if (st.state === 'capturing') {
      dotClass = 'meeting-dot live';
      label = 'Live ' + (st.bufferSec || 0) + 's';
      isLive = true;
    } else if (st.state === 'starting') {
      dotClass = 'meeting-dot starting';
      label = 'Starting…';
    } else if (st.state === 'recovering') {
      dotClass = 'meeting-dot starting';
      label = 'Reconnecting…';
    } else if (st.state === 'device_lost') {
      dotClass = 'meeting-dot lost';
      label = 'Lost';
    }
    meetingBadge.classList.toggle('is-live', isLive);
    pillMeetingBadge.classList.toggle('is-live', isLive);
    meetingDot.className = dotClass;
    meetingLabel.textContent = label;
    pillMeetingDot.className = dotClass;
    pillMeetingLabel.textContent = label;
    renderSideBar();
  }

  listen('meeting_status', function (event) {
    if (event.payload) {
      meetingStatus = event.payload;
      renderMeetingStatus();
    }
  }).catch(function () {});

  listen('phone_status', function (event) {
    if (event.payload) {
      phoneStatus = event.payload;
      phoneRunning = !!phoneStatus.running;
      if (phoneRunning && typeof phoneStatus.streamGen === 'number') {
        phoneActiveGen = phoneStatus.streamGen;
      } else if (!phoneRunning) {
        phoneActiveGen = -1;
      }
      if (
        phoneStatus.state === 'reconnecting' ||
        phoneStatus.state === 'disconnected' ||
        phoneStatus.state === 'idle'
      ) {
        // Keep what is on screen identical to what `See phone` can send:
        // clear the picture and turn Freeze off whenever disconnected or reconnecting.
        phoneStatus.frozen = false;
        phoneNeedsKey = true;
        if (phoneStatus.state !== 'reconnecting') {
          phoneSpsPps = null;
        }
        clearPhoneCanvas();
      }
      renderPhoneStatus();
    }
  }).catch(function () {});

  listen('phone_panic_clear', function () {
    phoneTouchActive = false;
    phoneRunning = false;
    phoneActiveGen = -1;
    phoneSpsPps = null;
    phoneStatus.running = false;
    phoneStatus.frozen = false;
    phoneStatus.controlOn = false;
    closePhoneDecoder();
    clearPhoneCanvas();
    renderPhoneStatus();
  }).catch(function () {});

  listen('panic', function () {
    expandedHeard = {};
    meetingStatus = { state: 'off', bufferSec: 0, bufferCapSec: 45, level: 0 };
    renderMeetingStatus();
    phoneRunning = false;
    phoneActiveGen = -1;
    phoneSpsPps = null;
    closePhoneDecoder();
    clearPhoneCanvas();
    setDisplayPanelOpen(false);
    hoverTopBar = false;
    hoverSideBar = false;
    sidebarPinned = false;
    syncTopBarExpanded();
    syncSideBarVisibility();
    showNotice('');
    questionInput.value = '';
    if (document.activeElement === questionInput) {
      endingByKey = true;
      questionInput.blur();
      setTimeout(function () {
        endingByKey = false;
      }, 0);
    }
    textInputActive = false;
  }).catch(function () {});

  function renderDiag(d) {
    if (!d) return;
    if (!d.protected || d.affinity !== 17 || d.error) {
      protectWarning.hidden = false;
      protectWarning.textContent = d.error || ('Capture protection warning: affinity=' + d.affinity);
    } else {
      protectWarning.hidden = true;
      protectWarning.textContent = '';
    }
    var curDpr = window.devicePixelRatio || 1;
    if (curDpr !== lastDpr) {
      lastDpr = curDpr;
      pushInteractiveRects();
    }
  }

  listen('diag', function (event) {
    renderDiag(event.payload);
  }).catch(function () {});

  historyScroll.addEventListener('scroll', pushInteractiveRects);

  var resizeObserver = new ResizeObserver(function () {
    var tbHeight = topbar.getBoundingClientRect().height || 38;
    displayPanel.style.top = Math.round(tbHeight + 8) + 'px';
    if (phoneFrozenFrame) {
      renderPhoneFrame(phoneFrozenFrame);
    } else if (phoneLastFrameSize.w > 0 && phoneLastFrameSize.h > 0) {
      fitPhoneCanvas(phoneLastFrameSize.w, phoneLastFrameSize.h);
    }
    pushInteractiveRects();
  });
  resizeObserver.observe(document.documentElement);
  resizeObserver.observe(topbar);
  resizeObserver.observe(sidebar);
  resizeObserver.observe(historyScroll);
  resizeObserver.observe(phoneStage);

  window.addEventListener('resize', pushInteractiveRects);
  window.addEventListener('load', function () {
    invoke('get_settings')
      .then(function (s) {
        if (s) settings = s;
        applyLook();
        applySideBarSide();
        applyShellState();
      })
      .catch(function () {
        applyLook();
        applySideBarSide();
        applyShellState();
      });
    invoke('get_ai_state')
      .then(function (st) {
        if (st) {
          aiState = st;
          renderAiState();
        }
      })
      .catch(function () {});
    invoke('get_meeting_status')
      .then(function (ms) {
        if (ms) {
          meetingStatus = ms;
          renderMeetingStatus();
        }
      })
      .catch(function () {});
    invoke('get_phone_status_cmd')
      .then(function (ps) {
        if (ps) {
          phoneStatus = ps;
          phoneRunning = !!ps.running;
          if (phoneRunning && typeof ps.streamGen === 'number') {
            phoneActiveGen = ps.streamGen;
          }
          renderPhoneStatus();
        }
      })
      .catch(function () {});
    invoke('get_hotkey_warning')
      .then(function (w) {
        if (w) {
          hotkeyWarning.textContent = w;
          hotkeyWarning.hidden = false;
        }
      })
      .catch(function () {});
    invoke('get_diag').then(renderDiag).catch(function () {});
  });
})();
