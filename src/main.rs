use clap::Parser;
use dotenv::dotenv;
use reqwest::Client;
use serde::Deserialize;
use std::env;
use std::process;
use regex::Regex;

/// CLI Arguments
#[derive(Parser, Debug)]
#[command(name = "specter-osint")]
#[command(about = "Lightning-fast OSINT aggregator with confidence scoring", long_about = None)]
struct Args {
    /// The target or query to search for
    #[arg(short, long)]
    query: String,

    /// Minimum confidence score to display (0-100)
    #[arg(short, long, default_value_t = 30)]
    min_confidence: u8,
}

/// Structs to deserialize the Google Custom Search API response
#[derive(Deserialize, Debug)]
struct SearchResponse {
    items: Option<Vec<SearchItem>>,
}

#[derive(Deserialize, Debug, Clone)]
struct SearchItem {
    title: String,
    link: String,
    snippet: String,
}

/// Struct to hold our final scored intelligence
#[derive(Debug)]
struct IntelligenceData {
    title: String,
    url: String,
    snippet: String,
    confidence: u8,
    reasoning: Vec<String>,
}

/// Confidence Scoring Engine - Custom heuristic algorithm for filtering noise
fn evaluate_confidence(query: &str, item: &SearchItem) -> IntelligenceData {
    let mut score = 50; // Base score
    let mut reasoning = Vec::new();
    let url_lower = item.link.to_lowercase();
    let snippet_lower = item.snippet.to_lowercase();
    let query_lower = query.to_lowercase();

    // 1. Domain Reputation Heuristics
    if url_lower.contains(".gov/") || url_lower.contains(".mil/") {
        score += 35;
        reasoning.push("High trust TLD (.gov / .mil)".to_string());
    } else if url_lower.contains(".edu/") {
        score += 20;
        reasoning.push("Academic TLD (.edu)".to_string());
    } else if url_lower.contains("wikipedia.org") || url_lower.contains("github.com") {
        score += 15;
        reasoning.push("Known reputable domain".to_string());
    } else if url_lower.contains("reddit.com") || url_lower.contains("twitter.com") {
        score -= 10;
        reasoning.push("Social media/forum (User-generated, lower inherent trust)".to_string());
    }

    // 2. Keyword Density & Context Matching
    // Check if the exact query exists in the snippet
    if snippet_lower.contains(&query_lower) {
        score += 15;
        reasoning.push("Exact query match found in snippet context".to_string());
    }

    // Check individual keyword presence
    let keywords: Vec<&str> = query_lower.split_whitespace().collect();
    let mut matched_keywords = 0;
    for kw in &keywords {
        if snippet_lower.contains(kw) || item.title.to_lowercase().contains(kw) {
            matched_keywords += 1;
        }
    }
    
    let keyword_ratio = matched_keywords as f32 / keywords.len() as f32;
    if keyword_ratio >= 1.0 {
        score += 10;
        reasoning.push("All query keywords present in result".to_string());
    } else if keyword_ratio < 0.5 {
        score -= 20;
        reasoning.push("Missing primary keywords in context".to_string());
    }

    // 3. Regex Pattern Matching (Example: Looking for datestamps or specific formats)
    // If the snippet contains numbers/dates, it might be more factual (rough heuristic)
    let date_re = Regex::new(r"\b(19|20)\d{2}\b").unwrap();
    if date_re.is_match(&item.snippet) {
        score += 5;
        reasoning.push("Contains temporal data (dates/years)".to_string());
    }

    // Cap score at 100 and floor at 0
    let final_score = score.clamp(0, 100) as u8;

    IntelligenceData {
        title: item.title.clone(),
        url: item.link.clone(),
        snippet: item.snippet.clone(),
        confidence: final_score,
        reasoning,
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Load API keys from .env file
    dotenv().ok();
    let args = Args::parse();

    // To use Google Custom Search, you need an API Key and a Search Engine ID (CX)
    let api_key = env::var("GOOGLE_API_KEY").unwrap_or_else(|_| {
        eprintln!("❌ GOOGLE_API_KEY not found in .env");
        process::exit(1);
    });
    
    let cx = env::var("GOOGLE_CX").unwrap_or_else(|_| {
        eprintln!("❌ GOOGLE_CX (Search Engine ID) not found in .env");
        process::exit(1);
    });

    println!("🔍 Searching public web for: '{}'", args.query);
    println!("⚙️  Applying confidence heuristics...\n");

    let client = Client::new();
    let url = format!(
        "https://www.googleapis.com/customsearch/v1?q={}&key={}&cx={}",
        urlencoding::encode(&args.query),
        api_key,
        cx
    );

    // Execute the search
    let response = client.get(&url).send().await?;

    if !response.status().is_success() {
        eprintln!("❌ API Request failed: Status {}", response.status());
        process::exit(1);
    }

    let search_results: SearchResponse = response.json().await?;

    let mut intelligence_report: Vec<IntelligenceData> = Vec::new();

    // Process and score each result
    if let Some(items) = search_results.items {
        for item in items {
            let scored_data = evaluate_confidence(&args.query, &item);
            if scored_data.confidence >= args.min_confidence {
                intelligence_report.push(scored_data);
            }
        }
    } else {
        println!("No results found.");
        return Ok(());
    }

    // Sort by confidence (highest first)
    intelligence_report.sort_by(|a, b| b.confidence.cmp(&a.confidence));

    // Print the formatted report
    println!("==================================================");
    println!("🛡️  OSINT AGGREGATION REPORT");
    println!("==================================================");
    
    for (i, data) in intelligence_report.iter().enumerate() {
        println!("\n[{}] CONFIDENCE: {}% | {}", i + 1, data.confidence, data.title);
        println!("🔗 Source: {}", data.url);
        println!("📝 Snippet: \"{}\"", data.snippet.replace('\n', " "));
        println!("🧠 Scoring Logic:");
        for reason in &data.reasoning {
            println!("   + {}", reason);
        }
    }
    println!("\n==================================================");

    Ok(())
}
