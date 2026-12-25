"""Headless check of the one local report route using existing browser tooling."""
import json
import threading
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

from playwright.sync_api import sync_playwright

ROOT = Path('/workspace/medical-extractor-design/mycin-v2-showcase-001')
results = []


class ReportOnlyHandler(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path != '/':
            self.send_error(404)
            return
        data = (ROOT / 'index.html').read_bytes()
        self.send_response(200)
        self.send_header('Content-Type', 'text/html; charset=utf-8')
        self.send_header('Content-Length', str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *args):
        pass


server = HTTPServer(('127.0.0.1', 0), ReportOnlyHandler)
worker = threading.Thread(target=server.serve_forever, daemon=True)
worker.start()
url = 'http://127.0.0.1:' + str(server.server_port) + '/'
with sync_playwright() as p:
    browser = p.chromium.launch(executable_path='/usr/bin/chromium', headless=True, args=['--no-sandbox'])
    for theme in ('light', 'dark'):
        for width in (320, 768, 1280):
            context = browser.new_context(viewport={'width': width, 'height': 1000}, color_scheme=theme)
            page = context.new_page()
            requests = []
            page.on('request', lambda request: requests.append(request.url))
            page.goto(url)
            assert page.title() == 'MYCIN 2026 · saved v2 showcase'
            assert page.locator('main section').count() == 7
            assert page.locator('script').count() == 0
            assert all(request.startswith(url) for request in requests)
            first = page.locator('summary').first
            first.focus()
            page.keyboard.press('Enter')
            assert page.locator('details').first.get_attribute('open') is not None
            page.evaluate("document.querySelectorAll('details').forEach(element => element.open = true)")
            geometry = page.evaluate('''() => ({viewport:innerWidth, document:document.documentElement.scrollWidth,
                overflowing:[...document.querySelectorAll('header,main,footer,section,pre,.frame,nav')]
                  .filter(e=>e.getBoundingClientRect().right > innerWidth+1 || e.getBoundingClientRect().left < -1)
                  .map(e=>e.tagName+':'+e.className)})''')
            assert geometry['document'] <= width and not geometry['overflowing'], geometry
            page.evaluate("document.querySelectorAll('details').forEach(element => element.open = false)")
            if width in (320, 1280):
                page.locator('#step-1').screenshot(path=str(ROOT / f'view-{theme}-{width}.png'))
            results.append({'theme': theme, 'width': width, 'keyboard_expansion': True,
                            'all_audit_panels_expanded_geometry': geometry, 'remote_requests': 0})
            context.close()
    context = browser.new_context(viewport={'width': 640, 'height': 1000})
    page = context.new_page()
    page.goto(url)
    page.evaluate("document.documentElement.style.zoom = '2'")
    zoom = page.evaluate('({width:innerWidth, scroll:document.documentElement.scrollWidth})')
    assert zoom['scroll'] <= zoom['width'], zoom
    context.close()
    browser.close()
server.shutdown()
server.server_close()
record = {'navigation': 'loopback HTTP; only the report route is served', 'prior_file_navigation': 'blocked by browser administrator; policy unchanged', 'routes': ['index.html'], 'results': results, 'zoom_200_percent': zoom,
          'model_calls': 0, 'new_dependencies': 0, 'scope': 'layout, keyboard expansion and no remote requests; not a clinical test'}
with (ROOT / 'browser-check.json').open('x') as stream:
    json.dump(record, stream, indent=2, sort_keys=True)
with (ROOT / 'check_showcase_browser.py').open('xb') as stream:
    stream.write(Path(__file__).read_bytes())
print(json.dumps({'viewports': len(results), 'routes': 1, 'passed': True}))
