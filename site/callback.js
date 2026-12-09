(function () {
  const badge = document.getElementById('status-badge');
  const heading = document.getElementById('heading');
  const desc = document.getElementById('desc');
  const codeBox = document.getElementById('code-box');
  const errBox = document.getElementById('err-box');
  const urlOut = document.getElementById('url-out');
  const errOut = document.getElementById('err-out');

  const params = new URLSearchParams(window.location.search);
  const rawCode = (params.get('code') || '').trim();
  const rawState = (params.get('state') || '').trim();
  const errCode = (params.get('error') || '').trim();
  const errDesc = (params.get('error_description') || '').trim();
  const err = [errCode, errDesc].filter(Boolean).join(': ');

  // Always scrub OAuth query/fragment from browser history on both success and error paths.
  if (
    (window.location.search || window.location.hash) &&
    window.history &&
    window.history.replaceState
  ) {
    window.history.replaceState(null, '', window.location.pathname);
  }

  // Clickjacking defense-in-depth (static <meta> CSP ignores frame-ancestors).
  if (window.top !== window.self) {
    badge.textContent = 'Blocked';
    badge.className = 'badge err';
    heading.textContent = 'Embedded frame blocked';
    desc.textContent =
      'For security, KanalCast OAuth callbacks cannot be displayed inside an iframe. Restart sign-in directly from KanalCast.';
    errOut.value = 'frame_blocked: OAuth callback must be opened in a top-level browser tab.';
    errBox.classList.remove('hidden');
    return;
  }

  function wireCopy(btnId, inputEl, idleLabel) {
    const btn = document.getElementById(btnId);
    if (!btn || !inputEl) return;
    let resetTimer = null;
    btn.addEventListener('click', async function () {
      let copied = false;
      if (navigator.clipboard && typeof navigator.clipboard.writeText === 'function') {
        try {
          await navigator.clipboard.writeText(inputEl.value);
          copied = true;
        } catch (_) {
          copied = false;
        }
      }
      if (!copied) {
        inputEl.focus();
        inputEl.select();
      }
      btn.textContent = copied ? 'Copied!' : 'Select & press Ctrl+C';
      if (resetTimer !== null) {
        clearTimeout(resetTimer);
      }
      resetTimer = setTimeout(function () {
        resetTimer = null;
        btn.textContent = idleLabel;
      }, 2200);
    });
  }

  if (err) {
    badge.textContent = 'Error';
    badge.className = 'badge err';
    heading.textContent = 'Authorization was not completed';
    desc.textContent =
      'The platform returned an OAuth error. Review the message below and try again in KanalCast.';
    errOut.value = err;
    errBox.classList.remove('hidden');
  } else if (rawCode && !rawState) {
    badge.textContent = 'Missing State';
    badge.className = 'badge err';
    heading.textContent = 'Missing OAuth security state';
    desc.textContent =
      'The authorization response did not include the required CSRF state parameter. Start Step 1 again from KanalCast Settings.';
    errOut.value = 'missing_state: OAuth callback URL must contain both code and state.';
    errBox.classList.remove('hidden');
  } else if (rawCode && rawState) {
    const cleanParams = new URLSearchParams();
    cleanParams.set('code', rawCode);
    cleanParams.set('state', rawState);
    const canonicalUrl =
      window.location.origin + window.location.pathname + '?' + cleanParams.toString();

    badge.textContent = 'Ready to Copy';
    badge.className = 'badge ok';
    heading.textContent = 'Authorization code received';
    desc.textContent =
      'Click "Copy Full URL" (includes required CSRF state) and paste it into Step 2 inside KanalCast Settings.';
    urlOut.value = canonicalUrl;
    codeBox.classList.remove('hidden');
    wireCopy('copy-url', urlOut, 'Copy Full URL');
  }
})();
