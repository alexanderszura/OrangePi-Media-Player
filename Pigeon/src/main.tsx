import React from "react";
import ReactDOM from "react-dom/client";
import Play from "./Play";

const root = document.getElementById("root");

if (root) {
  ReactDOM.createRoot(root).render(
    <React.StrictMode>
      <Play />
    </React.StrictMode>
  );
} else {
  console.log("Failed to find root element to mount React app.");
}