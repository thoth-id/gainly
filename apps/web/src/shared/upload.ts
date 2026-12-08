interface PostedFile<T> {
  ok: boolean;
  body: T & { error?: string };
}

export async function postFile<T>(path: string, name: string, file: File, contentType: string): Promise<PostedFile<T> | null> {
  try {
    const res = await fetch(`${path}?name=${encodeURIComponent(name)}`, {
      method: "POST",
      headers: { "Content-Type": contentType },
      body: file,
    });
    return { ok: res.ok, body: (await res.json()) as PostedFile<T>["body"] };
  } catch {
    return null;
  }
}
