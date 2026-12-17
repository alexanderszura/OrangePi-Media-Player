import {
  type ApiMediaDetails,
  type MediaDetails,
  type SearchResult,
  type SearchResponse,
  type SeasonDetails,
  type SeasonDetailsResponse,

  toMediaDetails,
  toSearchResult,
  toSeasonDetails,
} from "./responses";

const MEDIA_BASE_URL = "https://api.themoviedb.org/3";
const SEARCH_ENDPOINT = "search/multi";
const MOVIE_DB_API_KEY = "54e00466a09676df57ba51c4ca30b1a6"

// ============================================================
// Helpers
// ============================================================

function completeUrl(
  endpoint: string,
  params: Record<string, string | number> = {},
): string {
  const url = new URL(`${MEDIA_BASE_URL}/${endpoint}`);

  url.searchParams.set("api_key", MOVIE_DB_API_KEY);
  url.searchParams.set("language", "en-US");

  for (const [key, value] of Object.entries(params)) {
    url.searchParams.set(key, String(value));
  }

  return url.toString();
}

async function fetchJson<T>(
  url: string,
  options?: RequestInit,
): Promise<T> {
  const controller = new AbortController();
  const externalSignal = options?.signal;
  const onAbort = () => controller.abort();
  externalSignal?.addEventListener("abort", onAbort, { once: true });

  const timeoutId = window.setTimeout(() => controller.abort(), 12000);
  try {
    const response = await fetch(url, {
      ...options,
      signal: controller.signal,
    });

    if (!response.ok) {
      throw new Error(
        `Request failed: ${response.status} ${response.statusText}`,
      );
    }

    return (await response.json()) as T;
  } finally {
    window.clearTimeout(timeoutId);
    externalSignal?.removeEventListener("abort", onAbort);
  }
}


// ============================================================
// Search
// ============================================================

export async function fetchSearchedMedia(
  query: string,
  signal?: AbortSignal,
): Promise<SearchResult[]> {
  const response = await fetchJson<SearchResponse>(
    completeUrl(SEARCH_ENDPOINT, { query }),
    { signal },
  );

  return response.results
    .filter(
      (result) =>
        result.media_type === "movie" ||
        result.media_type === "tv",
    )
    .map(toSearchResult);
}


// ============================================================
// Media Details
// ============================================================

export async function fetchTitleInfo(
  mediaType: "movie" | "tv",
  id: number,
  signal?: AbortSignal,
): Promise<MediaDetails> {
  const response = await fetchJson<ApiMediaDetails>(
    completeUrl(`${mediaType}/${id}`),
    { signal },
  );

  return toMediaDetails(response);
}

export function mediaImagePath(
  path: string | undefined | null,
  size: "w300" | "w342" | "w500" = "w500",
  nullValue = "/noImage.jpg",
): string {
  if (!path) {
    return nullValue;
  }

  if (path.startsWith("http://") || path.startsWith("https://")) {
    return path;
  }

  return `https://image.tmdb.org/t/p/${size}${path}`;
}

// ============================================================
// Season Details
// ============================================================

export async function fetchSeasonInfo(
  id: number,
  seasonNumber: number,
  signal?: AbortSignal,
): Promise<SeasonDetails> {
  const response = await fetchJson<SeasonDetailsResponse>(
    completeUrl(`tv/${id}/season/${seasonNumber}`),
    { signal },
  );

  return toSeasonDetails(response);
}

