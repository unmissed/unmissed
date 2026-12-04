const DOCKER_HOST = 'host.docker.internal';

function parse(url: string): URL | null {
    try {
        return new URL(url.trim());
    } catch {
        return null;
    }
}

/** Whether the URL points at this machine's loopback, which inside Docker is the container itself. */
export function isLoopback(url: string): boolean {
    const parsed = parse(url);

    if (parsed?.protocol !== 'http:' && parsed?.protocol !== 'https:') return false;

    const host = parsed.hostname;

    return host === 'localhost' || host === '[::1]' || host === '0.0.0.0' || /^127\.\d+\.\d+\.\d+$/.test(host);
}

/** The same URL with its host swapped for the Docker host, keeping the scheme, port, path and query. */
export function withDockerHost(url: string): string {
    const parsed = parse(url);

    if (!parsed) return url;

    parsed.hostname = DOCKER_HOST;
    const swapped = parsed.href;
    const addedSlash = parsed.pathname === '/' && !parsed.search && !parsed.hash && !url.trim().endsWith('/');

    return addedSlash ? swapped.slice(0, -1) : swapped;
}
