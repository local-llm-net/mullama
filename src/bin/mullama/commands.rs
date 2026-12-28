use super::args::{Cli, ServeArgs};
use super::remote_cmds::{handle_remote_action, RemoteOptions};
use super::{
    cli_stop_daemon, copy_model, create_model, embed_text, handle_cache_action,
    handle_daemon_action, list_all_models, list_models, load_model, ping_daemon, pull_model,
    remove_model, run_chat, run_model_with_prompt, run_server, search_models, set_default,
    show_model_details, show_repo_info, show_running_models, show_status, tokenize_text,
    unload_model, Commands,
};

pub(crate) async fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error>> {
    match cli.command {
        Commands::Acp { model, port } => super::acp::run(model, port).await?,
        Commands::Hardware => {
            use mullama::daemon::hardware;
            let devices = hardware::gpus();
            println!(
                "CPU: {} physical cores, {} logical CPUs",
                num_cpus::get_physical(),
                num_cpus::get()
            );
            if let Some((used, total)) = mullama::memory_monitor::get_system_memory() {
                println!(
                    "RAM: {} MiB available / {} MiB total",
                    total.saturating_sub(used) >> 20,
                    total >> 20
                );
            }
            println!(
                "Defaults: {} threads, {} context(s)",
                hardware::default_threads(),
                mullama::daemon::DEFAULT_CONTEXT_POOL_SIZE
            );
            if devices.is_empty() {
                println!("CPU only: no GPU available to this build. For GPU support use a compatible Vulkan or CUDA build.");
            }
            for gpu in devices {
                println!(
                    "{}: {} ({} MiB free / {} MiB total)",
                    gpu.backend,
                    gpu.name,
                    gpu.free_bytes >> 20,
                    gpu.total_bytes >> 20
                );
            }
        }
        Commands::List { verbose, json } => {
            list_all_models(verbose, json).await?;
        }
        Commands::Rm { name, force } => {
            remove_model(&name, force).await?;
        }
        Commands::Ps { socket, json } => {
            show_running_models(&socket, json).await?;
        }
        Commands::Show {
            name,
            modelfile,
            json,
        } => {
            show_model_details(&name, modelfile, json).await?;
        }
        Commands::Serve(args) => {
            let ServeArgs {
                model,
                mmproj,
                socket,
                no_ipc,
                http_port,
                http_addr,
                data_dir,
                no_ui,
                exit_on_load_error,
                api_key,
                require_api_key,
                max_tokens_limit,
                max_request_body_mb,
                max_concurrent_requests,
                max_requests_per_second,
                gpu_layers,
                context_size,
                context_pool_size,
                threads,
                verbose,
                tls_cert,
                tls_key,
                flash_attn,
                cache_type_k,
                cache_type_v,
                no_mmap,
                mlock,
                batch_size,
                ubatch_size,
                n_seq_max,
                rope_freq_base,
                rope_freq_scale,
                split_mode,
                defrag_thold,
                hydration,
                lan,
                tailscale,
                tailscale_https,
                remote_name,
                no_mdns,
            } = *args;
            if tls_cert.is_some() || tls_key.is_some() {
                eprintln!("Note: TLS is not yet supported natively. Use a reverse proxy (nginx, caddy) for HTTPS.");
            }
            if let Some(dir) = data_dir {
                std::fs::create_dir_all(&dir)?;
                let dir = dir.canonicalize().unwrap_or(dir);
                // Set before anything resolves a path; nothing else runs yet.
                std::env::set_var(mullama::paths::HOME_ENV, &dir);
            }
            let socket = if no_ipc {
                None
            } else {
                Some(socket.unwrap_or_else(default_serve_socket))
            };
            // Keep the server future off the Windows main thread's small stack.
            Box::pin(run_server(
                model,
                mmproj,
                socket,
                no_ui,
                exit_on_load_error,
                http_port,
                http_addr,
                api_key,
                require_api_key,
                max_tokens_limit,
                max_request_body_mb,
                max_concurrent_requests,
                max_requests_per_second,
                gpu_layers,
                context_size,
                context_pool_size,
                threads,
                verbose,
                flash_attn,
                cache_type_k,
                cache_type_v,
                no_mmap,
                mlock,
                batch_size,
                ubatch_size,
                n_seq_max,
                rope_freq_base,
                rope_freq_scale,
                split_mode,
                defrag_thold,
                hydration,
                RemoteOptions {
                    lan,
                    tailscale,
                    tailscale_https,
                    name: remote_name,
                    no_mdns,
                },
            ))
            .await?;
        }
        Commands::Chat { socket, timeout } => {
            run_chat(&socket, timeout)?;
        }
        Commands::Run {
            model,
            prompt,
            max_tokens,
            temperature,
            socket,
            image,
            http_port,
            gpu_layers,
            context_size,
            stats,
            flash_attn,
            cache_type_k,
            cache_type_v,
            no_mmap,
            mlock,
            batch_size,
        } => {
            run_model_with_prompt(
                &model,
                prompt.as_deref(),
                max_tokens,
                temperature,
                &socket,
                image.as_ref(),
                http_port,
                gpu_layers,
                context_size,
                stats,
                flash_attn,
                cache_type_k,
                cache_type_v,
                no_mmap,
                mlock,
                batch_size,
            )
            .await?;
        }
        Commands::Models { socket, verbose } => {
            list_models(&socket, verbose)?;
        }
        Commands::Load {
            spec,
            gpu_layers,
            context_size,
            mmproj,
            flash_attn,
            cache_type_k,
            cache_type_v,
            no_mmap,
            mlock,
            socket,
        } => {
            load_model(
                &socket,
                &spec,
                gpu_layers,
                context_size,
                mmproj,
                flash_attn,
                cache_type_k,
                cache_type_v,
                no_mmap,
                mlock,
            )?;
        }
        Commands::Unload { alias, socket } => {
            unload_model(&socket, &alias)?;
        }
        Commands::Default { alias, socket } => {
            set_default(&socket, &alias)?;
        }
        Commands::Status { socket, json } => {
            show_status(&socket, json)?;
        }
        Commands::Ping { socket } => {
            ping_daemon(&socket)?;
        }
        Commands::Stop { socket, force } => {
            cli_stop_daemon(&socket, force)?;
        }
        Commands::Tokenize {
            text,
            model,
            socket,
        } => {
            tokenize_text(&socket, &text, model.as_deref())?;
        }
        Commands::Embed {
            text,
            model,
            socket,
            json,
        } => {
            embed_text(&socket, &text, model.as_deref(), json)?;
        }
        Commands::Pull { spec, quiet } => {
            pull_model(&spec, !quiet).await?;
        }
        Commands::Cache { action } => {
            handle_cache_action(action).await?;
        }
        Commands::Search {
            query,
            limit,
            all,
            files,
        } => {
            search_models(&query, limit, !all, files).await?;
        }
        Commands::Info { repo } => {
            show_repo_info(&repo).await?;
        }
        Commands::Create {
            name,
            file,
            download,
            quiet,
        } => {
            create_model(&name, file, download, !quiet).await?;
        }
        Commands::Cp {
            source,
            destination,
        } => {
            copy_model(&source, &destination).await?;
        }
        Commands::Daemon { action } => {
            handle_daemon_action(action)?;
        }
        Commands::Remote { action } => {
            handle_remote_action(action).await?;
        }
    }

    Ok(())
}

/// The IPC socket `mullama serve` listens on when `--socket` isn't given: the
/// shared default, or one inside the data dir when MULLAMA_HOME is set (so a
/// private instance doesn't collide with a user's own daemon).
fn default_serve_socket() -> String {
    match mullama::paths::home_override() {
        #[cfg(unix)]
        Some(home) => format!("ipc://{}", home.join("mullama.sock").display()),
        #[cfg(windows)]
        Some(home) => {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            home.hash(&mut h);
            format!("ipc://mullama-{:016x}", h.finish())
        }
        _ => mullama::daemon::DEFAULT_SOCKET.to_string(),
    }
}
