import React from "react";
import ReactDOM from "react-dom/client";
import { createBrowserRouter, RouterProvider, Outlet } from "react-router-dom";
import NotFound from "./views/NotFound";
import Search from "./views/Media/Search";
import TVDetails from "./views/Media/TVDetails";
import MovieDetails from "./views/Media/MovieDetails";
import { fetchSeasonInfo, fetchTitleInfo } from "./api";
import EpisodeDetails from "./views/Media/EpisodeDetails";
import Play from "./views/Media/Play";
import Settings from "./views/Settings";
import Downloads from "./views/Downloads";
import { useSpatialNavigation } from "./spatialNavigation";
import "./styles/theme.css";
import "./styles/layout.css";
import { DataProvider } from "./dataContext";

function Layout() {
  useSpatialNavigation();
  return <Outlet />;
}

const router = createBrowserRouter([
  {
    path: "/",
    element: <Layout />,
    errorElement: <NotFound />,
    children: [
      { index: true, element: <Search /> },
      { path: "downloads", element: <Downloads /> },
      { path: "settings", element: <Settings /> },
      { path: "play/tv/:id/:season/:episode", element: <Play type="tv" /> },
      { path: "play/movie/:id", element: <Play type="movie" /> },
      {
        path: "title/TV/:id",
        element: <TVDetails />,
        loader: async ({ params }) => {
          return await fetchTitleInfo("tv", Number(params.id));
        },
      },
      {
        path: "title/TV/:id/:season/:episode",
        element: <EpisodeDetails />,
        loader: async ({ params }) => {
          return await fetchSeasonInfo(Number(params.id), Number(params.season));
        },
      },
      {
        path: "title/Movie/:id",
        element: <MovieDetails />,
        loader: async ({ params }) => {
          return await fetchTitleInfo("movie", Number(params.id));
        },
      },
    ],
  },
]);

const root = document.getElementById("root");

if (root) {
  ReactDOM.createRoot(root).render(
    <React.StrictMode>
      <DataProvider> 
        <RouterProvider router={router} />
      </DataProvider>
    </React.StrictMode>
  );
} else {
  console.log("Failed to find root element to mount React app.");
}