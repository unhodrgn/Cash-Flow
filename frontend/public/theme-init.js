// Apply the saved theme before first paint so dark mode does not flash light; ThemeProvider takes over after.
;(function () {
  var theme = null
  try {
    theme = localStorage.getItem('cashflow.theme')
  } catch {}
  if (theme === 'dark' || (theme !== 'light' && matchMedia('(prefers-color-scheme: dark)').matches)) {
    document.documentElement.classList.add('dark')
  }
})()
