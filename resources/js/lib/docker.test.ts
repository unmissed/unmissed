import { describe, expect, it } from 'vite-plus/test';
import { isLoopback, withDockerHost } from './docker';

describe('isLoopback', () => {
    it.each([
        'http://localhost:3000',
        'HTTP://LOCALHOST:3000/hooks',
        'https://127.0.0.1/hooks',
        'http://127.5.6.7:8000',
        'http://[::1]:3000/hooks',
        'http://0.0.0.0:4000',
    ])('flags %s', (url) => {
        expect(isLoopback(url)).toBe(true);
    });

    it.each([
        'https://app.example.com/hooks',
        'http://10.0.0.1:3000',
        'http://localhost.example.com',
        'http://host.docker.internal:3000',
        'ftp://localhost/hooks',
        'ws://localhost:3000',
        'not a url',
        '',
    ])('leaves %s alone', (url) => {
        expect(isLoopback(url)).toBe(false);
    });
});

describe('withDockerHost', () => {
    it('keeps the scheme, port, path and query', () => {
        expect(withDockerHost('https://localhost:3000/hooks/stripe?key=1')).toBe(
            'https://host.docker.internal:3000/hooks/stripe?key=1',
        );
    });

    it('does not add a trailing slash', () => {
        expect(withDockerHost('http://127.0.0.1:3000')).toBe('http://host.docker.internal:3000');
        expect(withDockerHost('http://[::1]:3000/')).toBe('http://host.docker.internal:3000/');
    });
});
