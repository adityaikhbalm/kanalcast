(function () {
  const params = new URLSearchParams(window.location.search);
  const rawCode = params.get('code');
  const errCode = params.get('error');
  const errDesc = params.get('error_description');
  const err = [errCode, errDesc].filter(Boolean).join(': ');
  const fullHref = window.location.href;

  // Always scrub OAuth query/fragment from browser history on both success and error paths.
  if ((window.location.search || window.location.hash) && window.history && window.history.replaceState) {
    window.history.replaceState(null, '', window.location.pathname);
  }

  const badge = document.getElementById('status-badge');
  const heading = document.getElementById('heading');
  const desc = document.getElementById('desc');
  const codeBox = document.getElementById('code-box');
  const errBox = document.getElementById('err-box');
  const codeOut = document.getElementById('code-out');
  const urlOut = document.getElementById('url-out');
  const errOut = document.getElementById('err-out');

  function wireCopy(btnId, inputEl, idleLabel) {
    const btn = document.getElementById(btnId);
    if (!btn || !inputEl) return;
    btn.addEventListener('click', async function () {
      try {
        await navigator.clipboard.writeText(inputEl.value);
      } catch (_) {
        inputEl.select();
        document.execCommand('copy');
      }
      btn.textContent = 'Copied!';
      setTimeout(function () {
        btn.textContent = idleLabel;
      }, 1800);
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
  } else if (rawCode) {
    const cleanCode = rawCode.trim().replace(/#_$/, '');
    badge.textContent = 'Ready to Copy';
    badge.className = 'badge ok';
    heading.textContent = 'Authorization code received';
    desc.textContent =
      'Click "Copy Full URL" (required for OAuth CSRF state verification) and paste it into Step 2 inside KanalCast Settings.';
    codeOut.value = cleanCode;
    urlOut.value = fullHref;
    codeBox.classList.remove('hidden');
    wireCopy('copy-url', urlOut, 'Copy Full URL (Recommended)');
    wireCopy('copy-code', codeOut, 'Copy Code Only');
  }
})();
