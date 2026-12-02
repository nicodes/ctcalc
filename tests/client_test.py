"""Exercise the packaged client against an owned loopback API fixture."""
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import subprocess
import threading
import unittest


BINARY = Path(os.environ.get('COOKBOOK_CLI_BINARY', 'target/debug/ctcalc' + ('.exe' if os.name == 'nt' else ''))).resolve()
SAMPLE = ('calculate', '--disinfectant', 'free_chlorine', '--pathogen', 'giardia', '--temperature', '10',
          '--log', '3', '--residual', '1', '--ph', '7')
READING = {'v': 1, 'ok': True, 'result': {'rounded': 112, 'interpolated': 112, 'formula': 115.775768, 'unit': 'mg·min/L'}}


@contextmanager
def api(status, reply):
    calls = []
    body = reply if isinstance(reply, bytes) else json.dumps(reply).encode()

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_args):
            pass

        def respond(self):
            request = self.rfile.read(int(self.headers.get('Content-Length', 0)))
            calls.append((self.command, self.path, self.headers, json.loads(request) if request else None))
            self.send_response(status)
            self.send_header('Content-Type', 'application/json')
            self.send_header('Content-Length', str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        do_GET = respond
        do_POST = respond

    with ThreadingHTTPServer(('127.0.0.1', 0), Handler) as server:
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            yield f'http://127.0.0.1:{server.server_port}/api/', calls
        finally:
            server.shutdown()
            thread.join(timeout=5)


class Client(unittest.TestCase):
    def invoke(self, url, *args):
        return subprocess.run(
            [str(BINARY), *args], capture_output=True, encoding='utf-8', timeout=10,
            env={**os.environ, 'CTCALC_API_URL': url, 'NO_PROXY': '127.0.0.1'},
        )

    def test_calculate_uses_the_api_with_no_credentials(self):
        with api(200, READING) as (url, calls):
            result = self.invoke('http://127.0.0.1:1', *SAMPLE, '--api', url)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn('112 mg·min/L', result.stdout)
            self.assertIn('115.776 mg·min/L', result.stdout)
            self.assertEqual(len(calls), 1)
            method, path, headers, payload = calls[0]
            self.assertEqual((method, path), ('POST', '/api/v1/calculate'))
            self.assertEqual(headers['Content-Type'], 'application/json')
            self.assertNotIn('Authorization', headers)
            self.assertEqual(payload, dict(disinfectant='free_chlorine', pathogen='giardia', temperature=10,
                                           inactivationLog=3, concentration=1, ph=7))

    def test_json_options_and_optional_chemistry(self):
        options = {'v': 1, 'ok': True, 'result': {'pairs': [
            {'disinfectant': 'ozone', 'pathogen': 'virus', 'inactivationLogs': [2, 3, 4], 'requiresWaterChemistry': False},
        ]}}
        with api(200, options) as (url, calls):
            result = self.invoke(url, '--json', 'options')
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(json.loads(result.stdout), options)
            self.assertEqual(calls[0][:2], ('GET', '/api/v1/options'))
        with api(200, READING) as (url, calls):
            result = self.invoke(url, 'calculate', '--disinfectant', 'ozone', '--pathogen', 'virus',
                                 '--temperature', '10', '--log', '3', '--json')
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(json.loads(result.stdout), READING)
            self.assertEqual(set(calls[0][3]), {'disinfectant', 'pathogen', 'temperature', 'inactivationLog'})

    def test_api_errors_exit_nonzero_and_keep_structured_details(self):
        error = {'v': 1, 'ok': False, 'error': {'code': 'invalid_input', 'field': 'temperature', 'message': 'Out of range'}}
        with api(422, error) as (url, calls):
            result = self.invoke(url, *SAMPLE, '--json')
            self.assertEqual(result.returncode, 1)
            self.assertEqual(json.loads(result.stdout), error)
            self.assertEqual(len(calls), 1)
        with api(200, b'<html>unexpected</html>') as (url, _):
            result = self.invoke(url, *SAMPLE)
            self.assertEqual(result.returncode, 1)
            self.assertIn('invalid response', result.stderr)


if __name__ == '__main__':
    unittest.main()
