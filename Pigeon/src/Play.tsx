const MEDIA_SERVER_URL = "https://cinesrc.st";

export default function Play() {  
  return (
    <div style={{ width: "100vw", height: "100vh", backgroundColor: "#000" }}>
      <iframe
        src={`${MEDIA_SERVER_URL}/embed/movie/${1726}`}
        width="100%"
        height="100%"
        allow="autoplay; fullscreen; picture-in-picture"
        style={{ border: "none", display: "block" }}
      />
    </div>
  );
}
