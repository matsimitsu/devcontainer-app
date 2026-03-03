#!/usr/bin/env bash

set -e

# Colors for output
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
BLUE='\033[0;34m'
NC='\033[0m' # No Color

# Script directory
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

# Function to print colored output
print_info() {
    echo -e "${BLUE}ℹ${NC} $1"
}

print_success() {
    echo -e "${GREEN}✓${NC} $1"
}

print_warning() {
    echo -e "${YELLOW}⚠${NC} $1"
}

print_error() {
    echo -e "${RED}✗${NC} $1"
}

# Function to extract version from Cargo.toml
get_version_from_toml() {
    local toml_file="$1"
    grep '^version = ' "$toml_file" | head -n 1 | sed 's/version = "\(.*\)"/\1/'
}

# Function to get current version from the workspace
get_current_version() {
    get_version_from_toml "service/Cargo.toml"
}

# Function to increment version (minor)
increment_minor_version() {
    local version="$1"
    local major minor patch

    IFS='.' read -r major minor patch <<< "$version"
    minor=$((minor + 1))
    echo "${major}.${minor}.${patch}"
}

# Function to update version in Cargo.toml
update_cargo_toml_version() {
    local toml_file="$1"
    local new_version="$2"

    if [[ "$OSTYPE" == "darwin"* ]]; then
        sed -i '' "s/^version = \".*\"/version = \"$new_version\"/" "$toml_file"
    else
        sed -i "s/^version = \".*\"/version = \"$new_version\"/" "$toml_file"
    fi
}

# Function to check if git working directory is clean
check_git_clean() {
    if [[ -n $(git status -s) ]]; then
        print_error "Git working directory is not clean. Please commit or stash your changes."
        exit 1
    fi
}

# Function to check if we're on main/master branch
check_git_branch() {
    local branch=$(git rev-parse --abbrev-ref HEAD)
    if [[ "$branch" != "main" && "$branch" != "master" ]]; then
        print_warning "You are on branch '$branch', not main/master."
        read -p "Continue anyway? (y/N) " -n 1 -r
        echo
        if [[ ! $REPLY =~ ^[Yy]$ ]]; then
            exit 1
        fi
    fi
}

# Function to validate version format
validate_version() {
    local version="$1"
    if [[ ! "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
        print_error "Invalid version format. Expected: MAJOR.MINOR.PATCH (e.g., 1.2.3)"
        exit 1
    fi
}

# Function to check if tag already exists
check_tag_exists() {
    local tag="$1"
    if git rev-parse "$tag" >/dev/null 2>&1; then
        print_error "Tag $tag already exists"
        exit 1
    fi
}

# Main script
main() {
    print_info "DevContainer App Release Script"
    echo

    # Check git state
    check_git_clean
    check_git_branch

    # Get current version
    current_version=$(get_current_version)
    print_info "Current version: ${GREEN}$current_version${NC}"

    # Calculate suggested version
    suggested_version=$(increment_minor_version "$current_version")
    print_info "Suggested version: ${GREEN}$suggested_version${NC}"
    echo

    # Get new version from user or use suggested
    if [[ $# -eq 0 ]]; then
        read -p "Enter new version [$suggested_version]: " new_version
        new_version=${new_version:-$suggested_version}
    else
        new_version="$1"
    fi

    # Validate version
    validate_version "$new_version"

    # Check if version is being downgraded
    if [[ "$new_version" == "$current_version" ]]; then
        print_error "New version is the same as current version"
        exit 1
    fi

    # Check if tag exists
    tag_name="v$new_version"
    check_tag_exists "$tag_name"

    # Confirm release
    echo
    print_warning "This will:"
    echo "  1. Update version in all Cargo.toml files: $current_version → $new_version"
    echo "  2. Create git commit with message: 'Release v$new_version'"
    echo "  3. Create and push git tag: $tag_name"
    echo "  4. Push changes to remote"
    echo
    read -p "Proceed with release? (y/N) " -n 1 -r
    echo
    if [[ ! $REPLY =~ ^[Yy]$ ]]; then
        print_info "Release cancelled"
        exit 0
    fi

    # Update versions in all Cargo.toml files
    print_info "Updating version in Cargo.toml files..."
    update_cargo_toml_version "runner/Cargo.toml" "$new_version"
    update_cargo_toml_version "service/Cargo.toml" "$new_version"
    update_cargo_toml_version "shared/Cargo.toml" "$new_version"
    print_success "Updated all Cargo.toml files"

    # Update Cargo.lock
    print_info "Updating Cargo.lock..."
    cargo check --quiet
    print_success "Updated Cargo.lock"

    # Git commit
    print_info "Creating git commit..."
    git add runner/Cargo.toml service/Cargo.toml shared/Cargo.toml Cargo.lock
    git commit -m "Release v$new_version"
    print_success "Created commit"

    # Create tag
    print_info "Creating git tag $tag_name..."
    git tag -a "$tag_name" -m "Release version $new_version"
    print_success "Created tag $tag_name"

    # Push changes
    print_info "Pushing changes to remote..."
    git push origin HEAD
    print_success "Pushed commit"

    print_info "Pushing tag to remote..."
    git push origin "$tag_name"
    print_success "Pushed tag"

    echo
    print_success "Release v$new_version completed successfully!"
    echo
    print_info "GitHub Actions will now build and publish the release."
    print_info "Check the progress at: https://github.com/$(git remote get-url origin | sed 's/.*github.com[:/]\(.*\)\.git/\1/')/actions"
}

# Show help
if [[ "$1" == "-h" || "$1" == "--help" ]]; then
    echo "Usage: $0 [VERSION]"
    echo
    echo "Release script for DevContainer App (job-runner + job-service)"
    echo
    echo "If VERSION is not provided, the script will suggest incrementing the minor version."
    echo
    echo "Examples:"
    echo "  $0          # Interactive mode with suggested version"
    echo "  $0 1.2.0    # Release version 1.2.0"
    echo
    exit 0
fi

main "$@"
